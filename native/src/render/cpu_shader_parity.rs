//! CI drift guard: executes `shaders/uber.vert.glsl` and `shaders/uber.frag.glsl` directly via
//! `shader_eval` (no graphics card required) and compares every output pixel byte-for-byte with
//! `CpuRenderer` across every record kind (`1, 3, 6, 7, 11, 15, 17, 18`), every `#ifdef` shader
//! variant (`R_INTERFACE_DATA_BUFFER`, `R_INTERFACE_SOLID_PAINT`, family/per-kind defines), and
//! every reachable branch. Fails immediately when either GLSL shader changes and `cpu.rs` does not
//! follow.
//!
//! Hardware tie-breaking inside `hardwareTexel` (`textureLod` with `uRepeatSampler`) cannot be
//! reproduced by `shader_eval`: non-tie `hardwareTexel` pixels (all 4 slots `0..=3`, clamped and
//! tiled) are executed directly in `shader_eval` with a strict non-tie guard, while boundary ties
//! are verified against the recorded goldens in `native/tests/goldens/snapped-image-records.json`
//! by `image_records::tests::cpu_snapped_image_pixels_match_canonical_canvas`.
//!
//! Known scope limits:
//! - Hardware `BlendMode` pipeline state in `gpu.rs` is validated against real GPUs by
//!   `cpu::tests::cpu_renderer_draws_core_kinds_and_matches_gpu` (blend math here mirrors it).
//! - Pure-expression `&&`/`||` sub-operands lowered by naga without branches are checked by pixel
//!   output rather than operand-level branch counters.

use super::cpu::CpuRenderer;
use super::geometry::grid_place;
use super::packet::{
    BlendMode, DrawBatch, FRAME_TARGET, LevelBytes, RenderPacket, RenderPass, TextureClass,
    TextureFormat, TextureId, TextureLevel, TextureUpload, byte_float_texels,
};
use super::shader_eval::{Coverage, Shader, ShaderEnv, ShaderTex};
use rustc_hash::FxHashMap;

/// Exact set of `switch (kind)` cases in `uber.frag.glsl`'s `main()`. Adding or removing a kind
/// without updating `cpu.rs` and this suite fails immediately.
const EXPECTED_SHADER_KINDS: &[i32] = &[1, 3, 6, 7, 11, 15, 17, 18];

/// Dead unused scalar overload in `uber.frag.glsl` (`int mulDiv255(int, int)`); the active
/// `ivec4 mulDiv255(ivec4, int)` overload stays required in coverage.
const DEAD_FRAG_FUNCTIONS: &[&str] = &["mulDiv255(i32, i32)"];

/// Fixed trig literals so Windows and Linux CI produce identical rotated inputs.
const SIN_042: f32 = 0.407_760_44;
const COS_042: f32 = 0.913_088_9;
const SIN_052: f32 = 0.496_880_14;
const COS_052: f32 = 0.867_819_2;

fn default_lut_bytes() -> Vec<u8> {
    let mut bytes = vec![0u8; 256 * 1024 * 4];
    for y in 0..8usize {
        for x in 0..8usize {
            let m = ((y & 1) << 5)
                | ((x & 1) << 4)
                | ((y & 2) << 2)
                | ((x & 2) << 1)
                | ((y & 4) >> 1)
                | ((x & 4) >> 2);
            let value = (((2 * m + 1) * 255 + 64) / 128) as u8;
            let offset = (256 * 256 + x + 8 * y) * 4;
            bytes[offset..offset + 4].copy_from_slice(&[value, value, value, 255]);
        }
    }
    bytes
}

fn conv12_byte(x: f32) -> u8 {
    let t = (x.clamp(0.0, 1.0) * 4096.0).floor() as i32;
    ((t * 255 + 2047) >> 12) as u8
}

fn blend_hw(dst: &mut [u8], src: [u8; 4], mode: BlendMode) {
    let sa = u32::from(src[3]);
    let inv = 255 - sa;
    match mode {
        BlendMode::Premultiplied => {
            if sa == 255 {
                dst.copy_from_slice(&src);
            } else {
                for c in 0..4 {
                    dst[c] = (u32::from(src[c]) + (u32::from(dst[c]) * inv + 127) / 255).min(255) as u8;
                }
            }
        }
        BlendMode::Image => {
            if sa == 255 {
                dst.copy_from_slice(&src);
            } else if sa != 0 {
                for c in 0..3 {
                    dst[c] = ((u32::from(src[c]) * sa + u32::from(dst[c]) * inv + 127) / 255) as u8;
                }
                dst[3] = (sa + (u32::from(dst[3]) * inv + 127) / 255).min(255) as u8;
            }
        }
    }
}

struct RefTexture {
    format: TextureFormat,
    levels: Vec<(u32, u32, Vec<u8>)>,
}

impl RefTexture {
    fn as_shader_tex(&self) -> ShaderTex<'_> {
        ShaderTex {
            format: self.format,
            levels: self.levels.iter().map(|(w, h, b)| (*w, *h, b.as_slice())).collect(),
        }
    }
}

struct EvalRun<'a> {
    vert: &'a Shader,
    frag: &'a Shader,
    vcov: Option<&'a mut Coverage>,
    fcov: Option<&'a mut Coverage>,
    lut: &'a [u8],
    allow_non_tie_hardware_sample: bool,
}

/// Executes `packet` through `uber.vert.glsl` and `uber.frag.glsl` via `shader_eval` and asserts
/// byte-for-byte frame equality against `CpuRenderer`.
fn assert_packet_matches_shaders(run: &mut EvalRun<'_>, packet: &RenderPacket, label: &str) {
    let mut cpu = CpuRenderer::new(None);
    cpu.render(packet).unwrap_or_else(|e| panic!("{label}: CpuRenderer failed: {e}"));
    let cpu_rgba = cpu.readback_rgba().expect("cpu readback");

    let mut textures: FxHashMap<TextureId, RefTexture> = FxHashMap::default();
    for upload in &packet.textures {
        textures.insert(
            upload.id,
            RefTexture {
                format: upload.format,
                levels: upload
                    .levels
                    .iter()
                    .map(|l| (l.width, l.height, l.bytes.to_vec()))
                    .collect(),
            },
        );
    }
    textures.entry(FRAME_TARGET).or_insert_with(|| RefTexture {
        format: TextureFormat::Rgba8,
        levels: vec![(packet.width, packet.height, vec![0u8; packet.width as usize * packet.height as usize * 4])],
    });

    for pass in &packet.passes {
        let mut target = textures.remove(&pass.target).unwrap_or_else(|| RefTexture {
            format: TextureFormat::Rgba8,
            levels: vec![(pass.width, pass.height, vec![0u8; pass.width as usize * pass.height as usize * 4])],
        });
        let dst = &mut target.levels[0].2;
        if let Some(clear) = pass.clear {
            for px in dst.chunks_exact_mut(4) {
                px.copy_from_slice(&clear);
            }
        }
        let adjust = [2.0 / pass.width as f32, -1.0, 2.0 / pass.height as f32, -1.0];
        let corners = [[0.0f32, 0.0], [0.0, 1.0], [1.0, 0.0], [1.0, 1.0]];

        for batch in &pass.batches {
            let env = ShaderEnv {
                texels: &packet.texels,
                glyphs: batch.glyphs.and_then(|id| textures.get(&id)).map(RefTexture::as_shader_tex),
                layer: batch.layer.and_then(|id| textures.get(&id)).map(RefTexture::as_shader_tex),
                images: std::array::from_fn(|i| {
                    batch.image_slots[i].and_then(|id| textures.get(&id)).map(RefTexture::as_shader_tex)
                }),
                lut: run.lut,
                allow_non_tie_hardware_sample: run.allow_non_tie_hardware_sample,
            };

            for &offset in &batch.record_offsets {
                let v = corners.map(|c| run.vert.run_vertex(&env, offset, c, adjust, run.vcov.as_deref_mut()));
                let pos = v.map(|vo| [
                    (vo.position[0] - adjust[1]) / adjust[0],
                    (-vo.position[1] - adjust[3]) / adjust[2],
                ]);
                let snap = |val: f32| (val * 256.0).round_ties_even() / 256.0;
                let min_x = snap(pos.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min));
                let max_x = snap(pos.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max));
                let min_y = snap(pos.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min));
                let max_y = snap(pos.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max));
                if !(min_x < max_x && min_y < max_y) {
                    continue;
                }
                let x0 = (min_x - 0.5).ceil().clamp(0.0, pass.width as f32) as u32;
                let x1 = (max_x - 0.5).ceil().clamp(0.0, pass.width as f32) as u32;
                let y0 = (min_y - 0.5).ceil().clamp(0.0, pass.height as f32) as u32;
                let y1 = (max_y - 0.5).ceil().clamp(0.0, pass.height as f32) as u32;

                // Map the 4 vertex outputs onto (TL, BL, TR, BR) by screen position so rotated
                // UV strips (fract(uvAt) > 0.25) interpolate from the exact vertex attributes.
                let mut at_tl = v[0];
                let mut at_bl = v[1];
                let mut at_tr = v[2];
                let mut at_br = v[3];
                let mid_x = 0.5 * (min_x + max_x);
                let mid_y = 0.5 * (min_y + max_y);
                for (vo, p) in v.iter().zip(&pos) {
                    match (p[0] >= mid_x, p[1] >= mid_y) {
                        (false, false) => at_tl = *vo,
                        (false, true) => at_bl = *vo,
                        (true, false) => at_tr = *vo,
                        (true, true) => at_br = *vo,
                    }
                }
                let bw = max_x - min_x;
                let bh = max_y - min_y;

                for py in y0..y1 {
                    let fy = py as f32 + 0.5;
                    if fy < min_y || fy >= max_y {
                        continue;
                    }
                    for px in x0..x1 {
                        let fx = px as f32 + 0.5;
                        if fx < min_x || fx >= max_x {
                            continue;
                        }
                        let (grad, uv) = if bw > 0.0 && bh > 0.0 {
                            let tx = (fx - min_x) / bw;
                            let ty = (fy - min_y) / bh;
                            let interp = |a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]| {
                                if tx + ty <= 1.0 {
                                    [
                                        a[0] + tx * (c[0] - a[0]) + ty * (b[0] - a[0]),
                                        a[1] + tx * (c[1] - a[1]) + ty * (b[1] - a[1]),
                                    ]
                                } else {
                                    [
                                        d[0] + (1.0 - tx) * (b[0] - d[0]) + (1.0 - ty) * (c[0] - d[0]),
                                        d[1] + (1.0 - tx) * (b[1] - d[1]) + (1.0 - ty) * (c[1] - d[1]),
                                    ]
                                }
                            };
                            (
                                interp(at_tl.gradient, at_bl.gradient, at_tr.gradient, at_br.gradient),
                                interp(at_tl.uv, at_bl.uv, at_tr.uv, at_br.uv),
                            )
                        } else {
                            ([0.0; 2], [0.0; 2])
                        };
                        if let Some(out) =
                            run.frag.run_fragment(&env, [fx, fy], v[0].record, grad, uv, run.fcov.as_deref_mut())
                        {
                            let src = [
                                conv12_byte(out[0]),
                                conv12_byte(out[1]),
                                conv12_byte(out[2]),
                                conv12_byte(out[3]),
                            ];
                            let idx = (py as usize * pass.width as usize + px as usize) * 4;
                            blend_hw(&mut dst[idx..idx + 4], src, batch.blend);
                        }
                    }
                }
            }
        }
        textures.insert(pass.target, target);
    }

    let shader_rgba = &textures.get(&FRAME_TARGET).expect("frame target").levels[0].2;
    if &cpu_rgba != shader_rgba {
        let mut diffs = Vec::new();
        for py in 0..packet.height as usize {
            for px in 0..packet.width as usize {
                let i = (py * packet.width as usize + px) * 4;
                if cpu_rgba[i..i + 4] != shader_rgba[i..i + 4] && diffs.len() < 8 {
                    diffs.push(format!(
                        "({px},{py}): cpu={:?} shader={:?}",
                        &cpu_rgba[i..i + 4],
                        &shader_rgba[i..i + 4]
                    ));
                }
            }
        }
        panic!(
            "{label}: CpuRenderer diverged from uber.vert.glsl / uber.frag.glsl (first diffs: {})",
            diffs.join(", ")
        );
    }
}

fn rgba8_upload(id: TextureId, w: u32, h: u32, bytes: Vec<u8>) -> TextureUpload {
    TextureUpload {
        id,
        revision: 1,
        format: TextureFormat::Rgba8,
        levels: vec![TextureLevel { width: w, height: h, bytes: LevelBytes::Owned(bytes) }],
        class: TextureClass::Source,
        tiled: None,
    }
}

fn make_pattern_rgba8(w: u32, h: u32, seed: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            if idx == 0 && seed == 0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else if idx == 1 && seed == 0 {
                out.extend_from_slice(&[24, 48, 72, 0]);
            } else if idx == 2 && seed == 0 {
                out.extend_from_slice(&[0, 48, 72, 0]);
            } else if idx == 3 && seed == 0 {
                out.extend_from_slice(&[0, 0, 72, 0]);
            } else if idx == 4 && seed == 0 {
                out.extend_from_slice(&[0, 120, 200, 255]);
            } else {
                let r = ((x * 37 + y * 53 + seed * 19 + 17) % 256) as u8;
                let g = ((x * 29 + y * 71 + seed * 31 + 41) % 256) as u8;
                let b = ((x * 61 + y * 13 + seed * 43 + 83) % 256) as u8;
                let a = if (x + y + seed).is_multiple_of(5) {
                    255
                } else {
                    (((x * 41 + y * 23 + seed * 17) % 200) + 40) as u8
                };
                out.extend_from_slice(&[r, g, b, a]);
            }
        }
    }
    out
}

fn make_pattern_premul_rgba8(w: u32, h: u32, seed: u32) -> Vec<u8> {
    let mut out = make_pattern_rgba8(w, h, seed);
    for px in out.chunks_exact_mut(4) {
        if px[3] == 0 {
            continue;
        }
        let a = u32::from(px[3]);
        px[0] = ((u32::from(px[0]) * a + 127) / 255) as u8;
        px[1] = ((u32::from(px[1]) * a + 127) / 255) as u8;
        px[2] = ((u32::from(px[2]) * a + 127) / 255) as u8;
    }
    out
}

fn make_r32_mask(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let v: f32 = if y == 0 && (x == 0 || x == 2) {
                0.0
            } else if (x == 1 && y == 0) || (x + 1 == w && y + 1 == h) {
                1.0
            } else {
                ((x + y) as f32 / (w + h) as f32).clamp(0.05, 0.95)
            };
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    out
}

/// Group gradient field (`kind 11`): values feed `gpu8Mul` directly (never `toBytes`), so `f = 0`,
/// `1e-6` (`shift >= 32`), and `8192.0` (`shift <= 0`) cover every `gpu8Mul` branch safely.
fn make_group_field(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((w * h * 16) as usize);
    for y in 0..h {
        for x in 0..w {
            let vals: [f32; 4] = if x == 0 && y == 0 {
                [0.0, 0.5, 1.0, 0.0]
            } else if x == 1 && y == 0 {
                [0.0, 1e-6, 8192.0, 0.8]
            } else if x == 2 && y == 0 {
                [1.0, 1.0, 1.0, 1.0]
            } else {
                [
                    (x as f32 + 0.5) / w as f32,
                    (y as f32 + 0.5) / h as f32,
                    0.65,
                    0.85,
                ]
            };
            for v in vals {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    out
}

/// Unit-range `[0, 1]` gradient field for `kind 7` (safe for both `toBytes` in 7D and `gpu8Tinted`
/// in 7E, with `1e-7` at `(10, 10)` hitting `gpu8Tinted`'s `shift >= 32` branch).
fn make_unit_field(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((w * h * 16) as usize);
    for y in 0..h {
        for x in 0..w {
            let vals: [f32; 4] = if x == 10 && y == 10 {
                [1e-7, 0.5, 0.75, 0.9]
            } else {
                [
                    (x as f32 + 0.5) / w as f32,
                    (y as f32 + 0.5) / h as f32,
                    0.65,
                    0.85,
                ]
            };
            for v in vals {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    out
}

fn simple_packet(
    width: u32,
    height: u32,
    texels: Vec<[f32; 4]>,
    batches: Vec<DrawBatch>,
    textures: Vec<TextureUpload>,
) -> RenderPacket {
    RenderPacket {
        width,
        height,
        texels,
        passes: vec![RenderPass {
            target: FRAME_TARGET,
            width,
            height,
            clear: Some([20, 30, 40, 255]),
            batches,
        }],
        textures,
        retire_textures: Vec::new(),
        unchanged: false,
    }
}

fn push_solid_rect(
    texels: &mut Vec<[f32; 4]>,
    quad: [f32; 4],
    clip: [f32; 4],
    hole: Option<[f32; 4]>,
    rgba: [u8; 4],
) -> u32 {
    let off = texels.len() as u32;
    texels.push(quad);
    texels.push(clip);
    texels.push([1.0, if hole.is_some() { 1.0 } else { 0.0 }, 0.0, 0.0]);
    texels.push(hole.unwrap_or([0.0; 4]));
    texels.push([0.0, f32::from(rgba[0]), f32::from(rgba[1]), f32::from(rgba[2])]);
    texels.push([f32::from(rgba[3]), 0.0, 0.0, 0.0]);
    off
}

struct RotRec {
    quad: [f32; 4],
    clip: [f32; 4],
    m: [f32; 4],
    tr: [f32; 4],
    shape: [f32; 4],
    t6: [f32; 4],
    t7: [f32; 4],
    t8: [f32; 4],
    rgba: [u8; 4],
}

fn push_rotated(texels: &mut Vec<[f32; 4]>, r: RotRec) -> u32 {
    let off = texels.len() as u32;
    texels.extend_from_slice(&[
        r.quad,
        r.clip,
        [3.0, 0.0, 0.0, 0.0],
        r.m,
        r.tr,
        r.shape,
        r.t6,
        r.t7,
        r.t8,
        [0.0, f32::from(r.rgba[0]), f32::from(r.rgba[1]), f32::from(r.rgba[2])],
        [f32::from(r.rgba[3]), 0.0, 0.0, 0.0],
    ]);
    off
}

struct ImgRec {
    slot: usize,
    quad: [f32; 4],
    node_rect: [f32; 4],
    f_mip: f32,
    flags: f32,
    tint: [f32; 4],
    mask: [f32; 4],
}

fn push_img_taps(texels: &mut Vec<[f32; 4]>, r: ImgRec) -> u32 {
    let off = texels.len() as u32;
    let w = r.quad[2] as usize;
    let h = r.quad[3] as usize;
    let tx0_off = 10usize;
    let ty0_off = tx0_off + w;
    let tx1_off = ty0_off + h;
    let ty1_off = tx1_off + w;
    texels.extend_from_slice(&[
        [r.quad[0], r.quad[1], r.quad[0] + r.quad[2], r.quad[1] + r.quad[3]],
        [0.0, 0.0, 16.0, 16.0],
        [6.0, 0.0, 0.0, 0.0],
        r.quad,
        r.node_rect,
        [r.slot as f32, 0.0, r.f_mip, r.flags],
        [tx0_off as f32, ty0_off as f32, tx1_off as f32, ty1_off as f32],
        r.tint,
        r.mask,
        [0.0; 4],
    ]);
    for i in 0..w {
        let a = (i % 8) as f32;
        let b = ((i + 1) % 8) as f32;
        let wt = if i == 0 { 0.0 } else if i == 1 { 256.0 } else { ((i * 53) % 255) as f32 };
        texels.push([a, b, wt, 0.0]);
    }
    for j in 0..h {
        let a = (j % 8) as f32;
        let b = ((j + 1) % 8) as f32;
        let wt = if j == 0 { 0.0 } else if j == 1 { 256.0 } else { ((j * 71) % 255) as f32 };
        texels.push([a, b, wt, 0.0]);
    }
    for i in 0..w {
        texels.push([(i % 4) as f32, ((i + 1) % 4) as f32, ((i * 41) % 256) as f32, 0.0]);
    }
    for j in 0..h {
        texels.push([(j % 4) as f32, ((j + 1) % 4) as f32, ((j * 67) % 256) as f32, 0.0]);
    }
    off
}

fn grid_quad_texels(corners: [[f64; 2]; 4]) -> [[f32; 4]; 2] {
    let g = corners.map(|[x, y]| [grid_place(x) as f32, grid_place(y) as f32]);
    [[g[0][0], g[0][1], g[1][0], g[1][1]], [g[2][0], g[2][1], g[3][0], g[3][1]]]
}

#[test]
fn cpu_renderer_matches_uber_shaders_across_all_kinds_and_branches() {
    let vert = Shader::vertex();
    let frag = Shader::fragment();
    let vert_buf = Shader::vertex_with_defines(&[("R_INTERFACE_DATA_BUFFER", "1")]);
    let frag_buf = Shader::fragment_with_defines(&[("R_INTERFACE_DATA_BUFFER", "1")]);
    let mut vcov = vert.coverage();
    let mut fcov = frag.coverage();
    let lut = default_lut_bytes();

    // 0. Structural guard: `uber.frag.glsl` must not add or rename a `switch (kind)` arm silently,
    //    and every `#ifdef` family/per-kind shader variant must parse cleanly with its exact kinds.
    assert_eq!(
        frag.main_switch_kinds(),
        EXPECTED_SHADER_KINDS,
        "uber.frag.glsl main() kinds changed; update cpu.rs and cpu_shader_parity.rs"
    );
    for (define, expected) in [
        ("R_INTERFACE_KINDS_CORE", &[1, 15, 18][..]),
        ("R_INTERFACE_KINDS_IMAGE", &[6, 7][..]),
        ("R_INTERFACE_KINDS_EFFECTS", &[3][..]),
        ("R_INTERFACE_KINDS_COMPOSITE", &[11, 17][..]),
        ("R_INTERFACE_KIND_1", &[1][..]),
        ("R_INTERFACE_KIND_3", &[3][..]),
        ("R_INTERFACE_KIND_6", &[6][..]),
        ("R_INTERFACE_KIND_7", &[7][..]),
        ("R_INTERFACE_KIND_11", &[11][..]),
        ("R_INTERFACE_KIND_15", &[15][..]),
        ("R_INTERFACE_KIND_17", &[17][..]),
        ("R_INTERFACE_KIND_18", &[18][..]),
    ] {
        let variant = Shader::fragment_with_defines(&[(define, "1")]);
        assert_eq!(variant.main_switch_kinds(), expected, "variant {define} kinds mismatch");
    }

    let mut run = EvalRun {
        vert: &vert,
        frag: &frag,
        vcov: Some(&mut vcov),
        fcov: Some(&mut fcov),
        lut: &lut,
        allow_non_tie_hardware_sample: false,
    };

    // -------------------------------------------------------------------------
    // KIND 1 (kindRect) + paintFloat + gradientColor + colorizer (kinds 0, 1, 2, 3 including n=1024)
    // + uber.vert.glsl clip shrink, fully-clipped empty quad, and vertex gradient
    // -------------------------------------------------------------------------
    let kind1_pkt = {
        let mut texels = byte_float_texels();
        let mut offsets = vec![
            // Solid rect with hole + partial clip (exercises main clip discard + kindRect hole discard)
            push_solid_rect(
                &mut texels,
                [1.0, 1.0, 15.0, 15.0],
                [2.0, 2.0, 14.0, 14.0],
                Some([5.0, 5.0, 10.0, 10.0]),
                [150, 90, 45, 200],
            ),
            // Solid opaque rect without hole (exercises kindRect !hole + fast opaque span)
            push_solid_rect(
                &mut texels,
                [6.0, 6.0, 9.0, 9.0],
                [0.0, 0.0, 16.0, 16.0],
                None,
                [220, 180, 30, 255],
            ),
            // Fully clipped-out rects (X-only and Y-only) covering both arms of `b.x >= b.z || b.y >= b.w`
            push_solid_rect(
                &mut texels,
                [1.0, 10.0, 3.0, 14.0],
                [10.0, 10.0, 14.0, 14.0],
                None,
                [255, 0, 0, 255],
            ),
            push_solid_rect(
                &mut texels,
                [10.0, 1.0, 14.0, 3.0],
                [10.0, 10.0, 14.0, 14.0],
                None,
                [255, 0, 0, 255],
            ),
        ];

        // Gradient kind 0 (empty gradient returning vec4(0.0))
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 4.0, 4.0],
                [0.0, 0.0, 16.0, 16.0],
                [1.0, 0.0, 0.0, 0.0],
                [0.0; 4],
                [1.0, 6.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 0.0],
            ]);
            offsets.push(off);
        }

        // Gradient kind 1 (single-interval mix, flags=0 unpremul, local matrix, hits t<0, 0..1, t>1)
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 16.0, 4.0],
                [0.0, 0.0, 16.0, 16.0],
                [1.0, 0.0, 0.0, 0.0],
                [0.0; 4],
                [1.0, 6.0, 0.0, 0.0],
                [0.0, 1.0, 2.0, 0.0],
                [1.0, 0.0, 1.0, 0.0],
                [0.125, 0.0, 0.0, 0.0],
                [-0.5, 0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.1, 0.2, 0.4, 0.8],
                [0.7, 0.3, 0.1, 0.9],
                [0.2, 0.8, 0.4, 0.5],
                [0.9, 0.3, 0.7, 1.0],
            ]);
            offsets.push(off);
        }

        // Gradient kind 2 (dual interval, flags = 1 | 2 -> opaque + vertex-interpolated vGradient.x)
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 4.0, 16.0, 8.0],
                [0.0, 0.0, 16.0, 16.0],
                [1.0, 0.0, 0.0, 6.0],
                [0.0; 4],
                [1.0, 6.0, 0.0, 0.0],
                [0.0, 0.0, 4.0, 0.0],
                [2.0, 3.0, 2.0, 0.0],
                [1.0 / 16.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
                [1.0, 1.0, 1.0, 1.0],
                [1.0, 0.0, 0.5, 0.0],
                [-0.5, 1.0, 0.0, 0.0],
                [0.1, 0.2, 0.3, 1.0],
                [0.8, 0.0, 0.5, 1.0],
                [0.5, 0.0, 0.0, 0.0],
            ]);
            offsets.push(off);
        }

        // Gradient kind 3 (n = 8, chunks = 2 -> early break + both binary branches + all 4 pos)
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 8.0, 16.0, 12.0],
                [0.0, 0.0, 16.0, 16.0],
                [1.0, 0.0, 0.0, 0.0],
                [0.0; 4],
                [1.0, 6.0, 0.0, 0.0],
                [0.0, 0.0, 8.0, 0.0],
                [3.0, 1.0, 8.0, 0.0],
                [1.0 / 16.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
                [1.0, 1.0, 1.0, 1.0],
                [0.125, 0.25, 0.375, 0.5],
                [0.625, 0.75, 0.875, 1.0],
                [0.4, 0.1, 0.2, 0.0], [0.2, 0.5, 0.1, 0.0], [0.1, 0.3, 0.6, 0.0], [0.5, 0.2, 0.3, 0.0],
                [0.3, 0.4, 0.2, 0.0], [0.6, 0.1, 0.4, 0.0], [0.2, 0.6, 0.5, 0.0], [0.1, 0.2, 0.7, 0.0],
                [0.1, 0.1, 0.1, 1.0], [0.15, 0.1, 0.2, 1.0], [0.2, 0.2, 0.1, 1.0], [0.1, 0.25, 0.2, 1.0],
                [0.25, 0.1, 0.25, 1.0], [0.1, 0.3, 0.15, 1.0], [0.2, 0.15, 0.2, 1.0], [0.25, 0.25, 0.1, 1.0],
            ]);
            offsets.push(off);
        }

        // Gradient kind 3 (n = 1024, chunks = 256 -> completes all 8 loop iterations, hitting loop exit `loop < 8`)
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 12.0, 4.0, 13.0],
                [0.0, 0.0, 16.0, 16.0],
                [1.0, 0.0, 0.0, 0.0],
                [0.0; 4],
                [1.0, 6.0, 0.0, 0.0],
                [0.0, 0.0, 12.0, 0.0],
                [3.0, 1.0, 1024.0, 0.0],
                [0.25, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
                [1.0, 1.0, 1.0, 1.0],
            ]);
            for chunk in 0..256usize {
                let base = (chunk * 4) as f32 / 1024.0;
                texels.push([base + 1.0 / 1024.0, base + 2.0 / 1024.0, base + 3.0 / 1024.0, base + 4.0 / 1024.0]);
            }
            for i in 0..1024usize {
                let f = (i % 16) as f32 / 32.0;
                texels.push([f, 0.2, 0.1, 0.0]);
            }
            for i in 0..1024usize {
                let f = (i % 16) as f32 / 32.0;
                texels.push([0.1 + f, 0.3, 0.2, 1.0]);
            }
            offsets.push(off);
        }

        simple_packet(
            16,
            16,
            texels,
            vec![DrawBatch { record_offsets: offsets, blend: BlendMode::Premultiplied, ..Default::default() }],
            Vec::new(),
        )
    };
    assert_packet_matches_shaders(&mut run, &kind1_pkt, "kind 1 (rect + gradients)");

    // Also verify `#ifdef R_INTERFACE_DATA_BUFFER` (desktop storage buffer path in both shaders)
    // and `#ifdef R_INTERFACE_SOLID_PAINT` + `R_INTERFACE_KIND_1` against `CpuRenderer`.
    {
        let mut buf_run = EvalRun {
            vert: &vert_buf,
            frag: &frag_buf,
            vcov: None,
            fcov: None,
            lut: &lut,
            allow_non_tie_hardware_sample: false,
        };
        assert_packet_matches_shaders(&mut buf_run, &kind1_pkt, "R_INTERFACE_DATA_BUFFER (vert + frag)");

        let mut solid_texels = byte_float_texels();
        let sr = push_solid_rect(&mut solid_texels, [1.0, 1.0, 12.0, 12.0], [0.0, 0.0, 16.0, 16.0], Some([4.0, 4.0, 8.0, 8.0]), [90, 140, 210, 220]);
        let solid_pkt = simple_packet(
            16,
            16,
            solid_texels,
            vec![DrawBatch { record_offsets: vec![sr], blend: BlendMode::Premultiplied, ..Default::default() }],
            Vec::new(),
        );
        let frag_solid = Shader::fragment_with_defines(&[
            ("R_INTERFACE_DATA_BUFFER", "1"),
            ("R_INTERFACE_KIND_1", "1"),
            ("R_INTERFACE_SOLID_PAINT", "1"),
        ]);
        let mut solid_run = EvalRun {
            vert: &vert_buf,
            frag: &frag_solid,
            vcov: None,
            fcov: None,
            lut: &lut,
            allow_non_tie_hardware_sample: false,
        };
        assert_packet_matches_shaders(&mut solid_run, &solid_pkt, "R_INTERFACE_SOLID_PAINT + KIND_1");
    }

    // -------------------------------------------------------------------------
    // KIND 3 (kindRotated): ALL flags (0, 1, 2, 4, 8, 32, 64), holes, strips, outlines, gridEdge low!=0
    // -------------------------------------------------------------------------
    {
        let mut texels = byte_float_texels();
        let mut offsets = Vec::new();
        let m_rot = [COS_042, -SIN_042, SIN_042, COS_042];

        // 3A. Flag 64 (inOutline): 5-vertex (odd count!) convex pentagon with nonzero max_radius and
        //     a horizontal axis-aligned edge passing directly through pixel centre y = 6.5.
        {
            let verts = [
                [4.0, 6.5],
                [14.0, 6.5],
                [16.0, 11.0],
                [9.5, 15.5],
                [2.5, 11.5],
            ];
            let mut closed: Vec<[f32; 2]> = verts.iter().map(|&[x, y]| [grid_place(x) as f32, grid_place(y) as f32]).collect();
            closed.push(closed[0]);
            let off = push_rotated(
                &mut texels,
                RotRec {
                    quad: [0.0, 0.0, 20.0, 20.0],
                    clip: [0.0, 0.0, 20.0, 20.0],
                    m: [1.0, 0.0, 0.0, 1.0],
                    tr: [0.0, 0.0, 9.5, 10.5],
                    shape: [6.0, 4.5, 0.0, 64.0],
                    t6: [11.0, 5.0, 1.5, 0.0],
                    t7: [0.0; 4],
                    t8: [0.0; 4],
                    rgba: [40, 140, 200, 220],
                },
            );
            for pair in closed.chunks(2) {
                let p0 = pair[0];
                let p1 = pair.get(1).copied().unwrap_or([0.0, 0.0]);
                texels.push([p0[0], p0[1], p1[0], p1[1]]);
            }
            offsets.push(off);
        }

        // 3B. Quarter turn (flags = 1) with hole
        offsets.push(push_rotated(
            &mut texels,
            RotRec {
                quad: [0.0, 0.0, 20.0, 20.0],
                clip: [0.0, 0.0, 20.0, 20.0],
                m: [0.0, -1.0, 1.0, 0.0],
                tr: [0.0, 0.0, 10.0, 10.0],
                shape: [6.0, 6.0, 2.0, 1.0],
                t6: [0.0; 4],
                t7: [3.0, 3.0, 17.0, 17.0],
                t8: [6.0, 6.0, 14.0, 14.0],
                rgba: [180, 60, 40, 210],
            },
        ));

        // 3C. Hard + !exact (flags = 4) with hole and strips = 0
        offsets.push(push_rotated(
            &mut texels,
            RotRec {
                quad: [0.0, 0.0, 20.0, 20.0],
                clip: [0.0, 0.0, 20.0, 20.0],
                m: m_rot,
                tr: [0.0, 0.0, 10.0, 10.0],
                shape: [6.0, 5.0, 2.0, 4.0],
                t6: [0.0; 4],
                t7: [0.0; 4],
                t8: [0.0; 4],
                rgba: [50, 190, 90, 180],
            },
        ));

        // 3D. Hard + exact (flags = 4 | 8) with hole and 4 gridQuad strips (strips = 11)
        {
            let outer = grid_quad_texels([[3.2, 4.1], [15.7, 3.6], [16.4, 15.2], [4.1, 16.1]]);
            let s0 = grid_quad_texels([[3.2, 4.1], [15.7, 3.6], [15.7, 6.2], [3.2, 6.2]]);
            let s1 = grid_quad_texels([[13.1, 3.6], [15.7, 3.6], [16.4, 15.2], [13.5, 15.2]]);
            let s2 = grid_quad_texels([[4.1, 13.0], [16.4, 13.0], [16.4, 15.2], [4.1, 16.1]]);
            let s3 = grid_quad_texels([[3.2, 4.1], [6.0, 4.1], [6.5, 16.1], [4.1, 16.1]]);
            let off = push_rotated(
                &mut texels,
                RotRec {
                    quad: [0.0, 0.0, 20.0, 20.0],
                    clip: [0.0, 0.0, 20.0, 20.0],
                    m: m_rot,
                    tr: [0.0, 0.0, 10.0, 10.0],
                    shape: [6.0, 5.0, 2.0, 12.0],
                    t6: [11.0, 0.0, 0.0, 0.0],
                    t7: outer[0],
                    t8: outer[1],
                    rgba: [120, 80, 200, 190],
                },
            );
            texels.extend_from_slice(&[s0[0], s0[1], s1[0], s1[1], s2[0], s2[1], s3[0], s3[1]]);
            offsets.push(off);
        }

        // 3D2. Hard + exact gridQuad specifically hitting `gridEdge` `high == 0 && low != 0` (at pixel (3,3):
        //      top edge from (901, 896) to (4224, 897) gives high=0, low=5) AND `high == 0 && low == 0`
        //      (left edge on x=896 at pixel (3,4) gives exact tie).
        offsets.push(push_rotated(
            &mut texels,
            RotRec {
                quad: [2.0, 2.0, 18.0, 18.0],
                clip: [0.0, 0.0, 20.0, 20.0],
                m: [1.0, 0.0, 0.0, 1.0],
                tr: [0.0, 0.0, 10.0, 10.0],
                shape: [7.0, 7.0, 0.0, 12.0],
                t6: [0.0; 4],
                t7: [901.0, 896.0, 4224.0, 897.0],
                t8: [4224.0, 4096.0, 896.0, 4096.0],
                rgba: [100, 170, 140, 200],
            },
        ));
        offsets.push(push_rotated(
            &mut texels,
            RotRec {
                quad: [2.0, 2.0, 18.0, 18.0],
                clip: [0.0, 0.0, 20.0, 20.0],
                m: [1.0, 0.0, 0.0, 1.0],
                tr: [0.0, 0.0, 10.0, 10.0],
                shape: [7.0, 7.0, 0.0, 12.0],
                t6: [0.0; 4],
                t7: [896.0, 896.0, 4096.0, 896.0],
                t8: [4096.0, 4096.0, 896.0, 4096.0],
                rgba: [70, 130, 160, 190],
            },
        ));

        // 3E. Soft turned quad (flags = 0, no hole)
        offsets.push(push_rotated(
            &mut texels,
            RotRec {
                quad: [0.0, 0.0, 20.0, 20.0],
                clip: [0.0, 0.0, 20.0, 20.0],
                m: m_rot,
                tr: [0.0, 0.0, 10.0, 10.0],
                shape: [5.5, 4.5, 0.0, 0.0],
                t6: [0.0; 4],
                t7: [0.0; 4],
                t8: [0.0; 4],
                rgba: [200, 150, 60, 170],
            },
        ));

        // 3F. Soft rotated border with translucent overlapping strips (opacity > 0) AND zero opacity
        offsets.push(push_rotated(
            &mut texels,
            RotRec {
                quad: [0.0, 0.0, 20.0, 20.0],
                clip: [0.0, 0.0, 20.0, 20.0],
                m: m_rot,
                tr: [0.0, 0.0, 10.0, 10.0],
                shape: [6.0, 6.0, 3.0, 0.0],
                t6: [0.0; 4],
                t7: [0.0; 4],
                t8: [0.0; 4],
                rgba: [128, 128, 128, 128],
            },
        ));
        offsets.push(push_rotated(
            &mut texels,
            RotRec {
                quad: [0.0, 0.0, 20.0, 20.0],
                clip: [0.0, 0.0, 20.0, 20.0],
                m: m_rot,
                tr: [0.0, 0.0, 10.0, 10.0],
                shape: [6.0, 6.0, 3.0, 0.0],
                t6: [0.0; 4],
                t7: [0.0; 4],
                t8: [0.0; 4],
                rgba: [0, 0, 0, 0],
            },
        ));

        // 3G. Rounded + exact + block slope (flags = 2 | 8)
        {
            let outer = grid_quad_texels([[3.5, 3.5], [16.5, 4.0], [16.0, 16.5], [3.0, 16.0]]);
            offsets.push(push_rotated(
                &mut texels,
                RotRec {
                    quad: [0.0, 0.0, 20.0, 20.0],
                    clip: [0.0, 0.0, 20.0, 20.0],
                    m: m_rot,
                    tr: [0.0, 0.0, 10.0, 10.0],
                    shape: [6.0, 5.0, 0.0, 10.0],
                    t6: [0.0, 2.5, 4.0, 1.5],
                    t7: outer[0],
                    t8: outer[1],
                    rgba: [170, 50, 130, 220],
                },
            ));
        }

        // 3H. Rounded + screen slope (flags = 2 | 32) + zero-matrix slope == 0 branch
        offsets.push(push_rotated(
            &mut texels,
            RotRec {
                quad: [0.0, 0.0, 20.0, 20.0],
                clip: [0.0, 0.0, 20.0, 20.0],
                m: m_rot,
                tr: [0.0, 0.0, 10.0, 10.0],
                shape: [6.0, 5.0, 0.0, 34.0],
                t6: [3.0, 1.5, 0.0, 4.0],
                t7: [0.0; 4],
                t8: [0.0; 4],
                rgba: [80, 190, 220, 210],
            },
        ));
        offsets.push(push_rotated(
            &mut texels,
            RotRec {
                quad: [0.0, 0.0, 4.0, 4.0],
                clip: [0.0, 0.0, 20.0, 20.0],
                m: [0.0, 0.0, 0.0, 0.0],
                tr: [0.0, 0.0, 2.0, 2.0],
                shape: [1.0, 1.0, 0.0, 34.0],
                t6: [0.5; 4],
                t7: [0.0; 4],
                t8: [0.0; 4],
                rgba: [90, 90, 90, 180],
            },
        ));
        // 3I & 3J. Quarter + rounded (`flags = 1 | 2` block slope and `1 | 2 | 32` screen slope) with
        //          `screen` 2px wider than `halfSize` and zero-radius corners to hit BOTH `boxDistance < 0.5`
        //          true and false in `cornerCoverageBlock` and `cornerCoverageScreen`, plus `ownSide` quarter turn.
        for flags in [3.0f32, 35.0] {
            offsets.push(push_rotated(
                &mut texels,
                RotRec {
                    quad: [0.0, 0.0, 20.0, 20.0],
                    clip: [0.0, 0.0, 20.0, 20.0],
                    m: [0.0, -1.0, 1.0, 0.0],
                    tr: [0.0, 0.0, 10.0, 10.0],
                    shape: [5.0, 5.0, 0.0, flags],
                    t6: [0.0, 2.0, 3.0, 0.0],
                    t7: [3.0, 3.0, 17.0, 17.0],
                    t8: [0.0; 4],
                    rgba: [110, 160, 210, 200],
                },
            ));
        }

        let pkt = simple_packet(
            20,
            20,
            texels,
            vec![DrawBatch { record_offsets: offsets, blend: BlendMode::Premultiplied, ..Default::default() }],
            Vec::new(),
        );
        assert_packet_matches_shaders(&mut run, &pkt, "kind 3 (rotated)");
    }

    // -------------------------------------------------------------------------
    // KIND 6 (kindImage): pixelated taps, bilinear (f=0), trilinear (f>0), corner mask,
    // all 8 image slots (0..=7) exercised via imageTexel & imageSize
    // -------------------------------------------------------------------------
    {
        let mut texels = byte_float_texels();
        let mut offsets = Vec::new();
        let mut uploads = Vec::new();
        let mut slots = [None; 8];
        for (s, slot) in slots.iter_mut().enumerate() {
            let id = TextureId(100 + s as u64);
            *slot = Some(id);
            if s == 7 {
                uploads.push(TextureUpload {
                    id,
                    revision: 1,
                    format: TextureFormat::R32Float,
                    levels: vec![TextureLevel { width: 12, height: 12, bytes: LevelBytes::Owned(make_r32_mask(12, 12)) }],
                    class: TextureClass::Mask,
                    tiled: None,
                });
            } else {
                uploads.push(TextureUpload {
                    id,
                    revision: 1,
                    format: TextureFormat::Rgba8,
                    levels: vec![
                        TextureLevel { width: 8, height: 8, bytes: LevelBytes::Owned(make_pattern_rgba8(8, 8, s as u32)) },
                        TextureLevel { width: 4, height: 4, bytes: LevelBytes::Owned(make_pattern_rgba8(4, 4, s as u32 + 10)) },
                    ],
                    class: TextureClass::Source,
                    tiled: None,
                });
            }
        }

        offsets.push(push_img_taps(
            &mut texels,
            ImgRec {
                slot: 0,
                quad: [0.0, 0.0, 8.0, 8.0],
                node_rect: [1.0, 1.0, 7.0, 7.0],
                f_mip: 0.0,
                flags: 1.0,
                tint: [1.0, 0.8, 0.0, 1.0],
                mask: [0.0; 4],
            },
        ));
        offsets.push(push_img_taps(
            &mut texels,
            ImgRec {
                slot: 1,
                quad: [8.0, 0.0, 8.0, 8.0],
                node_rect: [8.0, 0.0, 16.0, 8.0],
                f_mip: 0.0,
                flags: 0.0,
                tint: [0.9, 0.7, 0.5, 0.85],
                mask: [0.0; 4],
            },
        ));
        for s in 2..=6usize {
            offsets.push(push_img_taps(
                &mut texels,
                ImgRec {
                    slot: s,
                    quad: [(s - 2) as f32 * 2.0, 8.0, 6.0, 6.0],
                    node_rect: [0.0, 8.0, 16.0, 16.0],
                    f_mip: 112.0,
                    flags: 4.0,
                    tint: [0.95, 0.85, 0.75, 0.9],
                    mask: [7.0, 0.0, 0.0, 0.0],
                },
            ));
        }

        let mut batch = DrawBatch { record_offsets: offsets, blend: BlendMode::Image, ..Default::default() };
        batch.image_slots = slots;
        let pkt = simple_packet(16, 16, texels, vec![batch], uploads);
        assert_packet_matches_shaders(&mut run, &pkt, "kind 6 (snapped image)");
        // Also run kind 6 through `#ifdef R_INTERFACE_DATA_BUFFER` so `byteFloat`'s `uData[k >> 2]`
        // storage-buffer branch is executed and compared against `CpuRenderer`.
        let mut buf_run = EvalRun {
            vert: &vert_buf,
            frag: &frag_buf,
            vcov: None,
            fcov: None,
            lut: &lut,
            allow_non_tie_hardware_sample: false,
        };
        assert_packet_matches_shaders(&mut buf_run, &pkt, "kind 6 (R_INTERFACE_DATA_BUFFER byteFloat)");
    }

    // -------------------------------------------------------------------------
    // KIND 6 HARDWARE-UV PATH (`uber.vert.glsl` uvAt + `uber.frag.glsl` `hardwareTexel` slots 0..=3)
    // Runs directly through `shader_eval` on proven non-tie coordinates (strict >= 1/64 texel guard);
    // boundary ties are verified against `native/tests/goldens/snapped-image-records.json`.
    // -------------------------------------------------------------------------
    {
        let mut texels = byte_float_texels();
        let mut offsets = Vec::new();
        let mut uploads = Vec::new();
        let mut slots = [None; 8];
        for (s, slot) in slots[..4].iter_mut().enumerate() {
            let id = TextureId(700 + s as u64);
            *slot = Some(id);
            uploads.push(rgba8_upload(id, 8, 8, make_pattern_rgba8(8, 8, 5 + s as u32)));
        }

        for s in 0..4usize {
            let ox = (s as f32) * 4.0;
            let off = texels.len() as u32;
            // Alternate clamped (`head.z = 0`, `uvAt = 9.0` unrotated) and tiled (`head.z = 1`, `uvAt = 9.5` rotated corners).
            // Slot 0 uses 1:1 UV `[0..0.5]` over 4px (texel centres); slot 2 runs past 1.0 (`[0.75..1.25]`) so the
            // `clamp(uv, 0, 1 - 0.5/size)` in `sampleImageQuad` actively clamps pixels onto the last texel centre.
            // Tiled slots 1 & 3 shift UV by `1/32` (`0.25` texel) so every pixel centre lands 0.25 texel off boundaries;
            // slot 3 shifts past 1.0 (`[0.53125..1.53125]`) so repeat wrap is actively exercised as well.
            let tiled = (s & 1) == 1;
            let (uv_at, head_z, uv_rect) = if tiled {
                let rect = if s == 3 {
                    [0.53125, 0.53125, 1.53125, 1.53125]
                } else {
                    [0.03125, 0.03125, 1.03125, 1.03125]
                };
                (9.5, 1.0, rect)
            } else if s == 2 {
                (9.0, 0.0, [0.75, 0.75, 1.25, 1.25])
            } else {
                (9.0, 0.0, [0.0, 0.0, 0.5, 0.5])
            };
            texels.extend_from_slice(&[
                [ox, 0.0, ox + 4.0, 4.0],
                [0.0, 0.0, 16.0, 16.0],
                [6.0, uv_at, head_z, 0.0],
                [ox, 0.0, 4.0, 4.0],
                [ox, 0.0, ox + 4.0, 4.0],
                [s as f32, 0.0, 0.0, 1.0],
                [0.0; 4],
                [1.0, 1.0, 1.0, 1.0],
                [0.0; 4],
                uv_rect,
                [ox, 0.0, ox + 4.0, 4.0],
            ]);
            offsets.push(off);
        }

        // Verify uber.vert.glsl corner rotation directly for `uvAt = 9.0` vs `uvAt = 9.5`
        let v_env = ShaderEnv {
            texels: &texels,
            glyphs: None,
            layer: None,
            images: Default::default(),
            lut: &lut,
            allow_non_tie_hardware_sample: false,
        };
        let adjust = [2.0 / 16.0, -1.0, 2.0 / 16.0, -1.0];
        let corners = [[0.0f32, 0.0], [0.0, 1.0], [1.0, 0.0], [1.0, 1.0]];
        let v_unrot = corners.map(|c| vert.run_vertex(&v_env, offsets[0], c, adjust, None));
        assert_eq!(v_unrot.map(|o| o.uv), [[0.0, 0.0], [0.0, 0.5], [0.5, 0.0], [0.5, 0.5]]);
        let v_rot = corners.map(|c| vert.run_vertex(&v_env, offsets[1], c, adjust, None));
        assert_eq!(
            v_rot.map(|o| o.uv),
            [[1.03125, 0.03125], [0.03125, 0.03125], [1.03125, 1.03125], [0.03125, 1.03125]]
        );

        let mut batch = DrawBatch { record_offsets: offsets, blend: BlendMode::Image, ..Default::default() };
        batch.image_slots = slots;
        let pkt = simple_packet(16, 16, texels, vec![batch], uploads);
        run.allow_non_tie_hardware_sample = true;
        assert_packet_matches_shaders(&mut run, &pkt, "kind 6 (hardwareTexel non-tie slots 0..=3)");
        run.allow_non_tie_hardware_sample = false;
    }

    // -------------------------------------------------------------------------
    // KIND 7 (kindImageRotated): multi-quad, diagonal split, ownedLocal mitre bits,
    // fringe (all 4 edges + both triangles), pixelated/bilinear/trilinear, wrap/clamp,
    // rounded/unrounded, quarter, flag 16 gridCorners, flag 8 premul, flag 32 gradField (with 1e-7),
    // slot 8 (uLayer) + imageSize across all slots 0..=8
    // -------------------------------------------------------------------------
    {
        let mut texels = byte_float_texels();
        let mut offsets = Vec::new();
        let mut uploads = Vec::new();
        let mut slots = [None; 8];
        for (s, slot) in slots.iter_mut().enumerate() {
            let id = TextureId(200 + s as u64);
            *slot = Some(id);
            if s == 1 {
                uploads.push(TextureUpload {
                    id,
                    revision: 1,
                    format: TextureFormat::Rgba32Float,
                    levels: vec![TextureLevel { width: 20, height: 20, bytes: LevelBytes::Owned(make_unit_field(20, 20)) }],
                    class: TextureClass::Field,
                    tiled: None,
                });
            } else {
                uploads.push(TextureUpload {
                    id,
                    revision: 1,
                    format: TextureFormat::Rgba8,
                    levels: vec![
                        TextureLevel { width: 8, height: 8, bytes: LevelBytes::Owned(make_pattern_rgba8(8, 8, s as u32 + 20)) },
                        TextureLevel { width: 4, height: 4, bytes: LevelBytes::Owned(make_pattern_rgba8(4, 4, s as u32 + 30)) },
                    ],
                    class: TextureClass::Source,
                    tiled: None,
                });
            }
        }
        let layer_id = TextureId(299);
        uploads.push(TextureUpload {
            id: layer_id,
            revision: 1,
            format: TextureFormat::Rgba8,
            levels: vec![
                TextureLevel { width: 8, height: 8, bytes: LevelBytes::Owned(make_pattern_premul_rgba8(8, 8, 0)) },
                TextureLevel { width: 4, height: 4, bytes: LevelBytes::Owned(make_pattern_premul_rgba8(4, 4, 1)) },
            ],
            class: TextureClass::Layer,
            tiled: None,
        });

        let (s45, c45) = (std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2);

        // 7A. 45-degree rotated multi-quad centred on pixel centre (10.5, 10.5) so all 4 corners hit ownedLocal
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 20.0, 20.0],
                [0.0, 0.0, 20.0, 20.0],
                [7.0, 0.0, 0.0, 0.0],
                [c45, -s45, s45, c45],
                [4.0, 4.0, 10.5, 10.5],
                [0.0, 0.0, 8.0, 8.0],
                [0.0, 0.0, 20.0, 20.0],
                [0.0, 2.0, 0.0, 2.0],
                [1.0, 1.0, 1.0, 1.0],
                [0.0; 4],
                [0.0; 4],
                [c45, -s45, s45, c45],
                [4.0, 4.0, 10.5, 10.5],
                [1.0, -1.0, 0.0, (16 + 64) as f32],
                [0.0, 0.0, 4.0, 8.0],
                [-0.25, -0.25, 1.25, 1.25],
                [0.45, 1.0, 0.0, 0.0],
                [4.0, 0.0, 8.0, 8.0],
                [0.0, 0.0, 1.5, 1.5],
                [3.0, 1.0, 0.0, 0.0],
                [0.25, 0.75, 0.5, 1.0],
                [0.0, 0.6, 0.3, 0.9],
            ]);
            offsets.push(off);
        }

        // 7B. Pixelated rotated (flags=1) with wrap=false across slots 2..=7 (interior + fringe)
        for s in 2..=7usize {
            let off = texels.len() as u32;
            let shift = (s - 2) as f32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 12.0, 12.0],
                [0.0, 0.0, 20.0, 20.0],
                [7.0, 0.0, 0.0, 0.0],
                [COS_052, -SIN_052, SIN_052, COS_052],
                [3.0, 3.0, 5.0 + shift, 5.0 + shift],
                [0.0, 0.0, 6.0, 6.0],
                [0.0, 0.0, 20.0, 20.0],
                [s as f32, 1.0, 1.0, 2.0],
                [1.0, 0.9, 0.8, 1.0],
                [0.0; 4],
                [0.0; 4],
                [COS_052, -SIN_052, SIN_052, COS_052],
                [3.0, 3.0, 5.0 + shift, 5.0 + shift],
                [0.0; 4],
                [0.0, 0.0, 6.0, 6.0],
                [-0.1, -0.1, 1.1, 1.1],
                [0.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 1.0],
                [0.0, 1.0, 0.0, 1.0],
            ]);
            offsets.push(off);
        }

        // 7C. Rounded rotated (flags=4, !quarter, !large, block slope) with 2 quads (rounded + unrounded + gap
        //     for found < 0) and trailing grid corners at 16 + count*3 = 22
        {
            let gc = grid_quad_texels([
                [10.0 - f64::from(COS_052) * 5.0 + f64::from(SIN_052) * 4.0, 10.0 - f64::from(SIN_052) * 5.0 - f64::from(COS_052) * 4.0],
                [10.0 + f64::from(COS_052) * 5.0 + f64::from(SIN_052) * 4.0, 10.0 + f64::from(SIN_052) * 5.0 - f64::from(COS_052) * 4.0],
                [10.0 + f64::from(COS_052) * 5.0 - f64::from(SIN_052) * 4.0, 10.0 + f64::from(SIN_052) * 5.0 + f64::from(COS_052) * 4.0],
                [10.0 - f64::from(COS_052) * 5.0 - f64::from(SIN_052) * 4.0, 10.0 - f64::from(SIN_052) * 5.0 + f64::from(COS_052) * 4.0],
            ]);
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 20.0, 20.0],
                [0.0, 0.0, 20.0, 20.0],
                [7.0, 0.0, 0.0, 0.0],
                [COS_052, -SIN_052, SIN_052, COS_052],
                [5.0, 4.0, 10.0, 10.0],
                [0.0, 0.0, 10.0, 8.0],
                [0.0, 0.0, 20.0, 20.0],
                [0.0, 2.0, 4.0, 2.0],
                [1.0, 1.0, 1.0, 1.0],
                [2.0, 1.5, 2.5, 1.0],
                [0.0; 4],
                [COS_052, -SIN_052, SIN_052, COS_052],
                [5.0, 4.0, 10.0, 10.0],
                [0.0; 4],
                [0.0, 0.0, 4.0, 8.0],
                [0.0, 0.0, 1.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
                [6.0, 0.0, 10.0, 8.0],
                [0.0, 0.0, 1.0, 1.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0; 4],
                [0.0; 4],
                gc[0],
                gc[1],
            ]);
            offsets.push(off);
        }

        // 7C2. Rounded rotated with screen slope + large (`flags = 4 | 64 | 128`, hits `within` and `cornerCoverageScreen`)
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 20.0, 20.0],
                [0.0, 0.0, 20.0, 20.0],
                [7.0, 0.0, 0.0, 0.0],
                [COS_052, -SIN_052, SIN_052, COS_052],
                [4.0, 4.0, 10.0, 10.0],
                [0.0, 0.0, 8.0, 8.0],
                [0.0, 0.0, 20.0, 20.0],
                [0.0, 1.0, (4 + 64 + 128) as f32, 2.0],
                [1.0, 1.0, 1.0, 1.0],
                [0.0, 2.0, 2.5, 1.5],
                [0.0; 4],
                [COS_052, -SIN_052, SIN_052, COS_052],
                [4.0, 4.0, 10.0, 10.0],
                [0.0; 4],
                [0.0, 0.0, 8.0, 8.0],
                [0.0, 0.0, 1.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.0; 4],
                [0.0; 4],
                [0.0; 4],
                [0.0; 4],
            ]);
            offsets.push(off);
        }

        // 7C3. Rounded quarter turn (`flags = 4 | 2`) with 2 parts meeting on pixel row y=7.5 (l.x=4.0),
        //      so removing `ownSide` flips the seam pixels between the rounded and unrounded halves
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 14.0, 14.0],
                [0.0, 0.0, 20.0, 20.0],
                [7.0, 0.0, 0.0, 0.0],
                [0.0, -1.0, 1.0, 0.0],
                [4.0, 4.0, 7.5, 7.5],
                [0.0, 0.0, 8.0, 8.0],
                [2.0, 2.0, 12.0, 12.0],
                [0.0, 2.0, (4 + 2) as f32, 2.0],
                [1.0, 1.0, 1.0, 1.0],
                [0.0, 2.0, 2.5, 0.0],
                [0.0; 4],
                [0.0, -1.0, 1.0, 0.0],
                [4.0, 4.0, 7.5, 7.5],
                [0.0; 4],
                [0.0, 0.0, 4.0, 8.0],
                [0.0, 0.0, 1.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
                [4.0, 0.0, 8.0, 8.0],
                [0.0, 0.0, 1.0, 1.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0; 4],
                [0.0; 4],
            ]);
            offsets.push(off);
        }

        // 7D. Quarter turn (flags=2), slot 1 (unit-range Rgba32Float -> exercises imageSize case 1)
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 12.0, 12.0],
                [0.0, 0.0, 20.0, 20.0],
                [7.0, 0.0, 0.0, 0.0],
                [0.0, -1.0, 1.0, 0.0],
                [4.0, 4.0, 6.0, 6.0],
                [0.0, 0.0, 8.0, 8.0],
                [2.0, 2.0, 10.0, 10.0],
                [1.0, 1.0, 2.0, 1.0],
                [1.0, 1.0, 1.0, 1.0],
                [0.0; 4],
                [0.0; 4],
                [0.0, -1.0, 1.0, 0.0],
                [4.0, 4.0, 6.0, 6.0],
                [0.0; 4],
                [0.0, 0.0, 8.0, 8.0],
                [0.0, 0.0, 1.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.0; 4],
                [0.0; 4],
            ]);
            offsets.push(off);
        }

        // 7E. Hard grid-corner CanvasGroup (flags = 16 | 8 | 32, slot = 8 -> uLayer, gradient field in slot 1
        //     with 1e-7 at (10,10) hitting `gpu8Tinted`'s `shift >= 32` branch)
        {
            let gc = grid_quad_texels([[3.0, 3.0], [17.0, 4.0], [16.0, 17.0], [2.5, 16.0]]);
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 20.0, 20.0],
                [0.0, 0.0, 20.0, 20.0],
                [7.0, 0.0, 0.0, 0.0],
                [COS_052, -SIN_052, SIN_052, COS_052],
                [4.0, 4.0, 0.0, 0.0],
                [0.0, 0.0, 12.0, 12.0],
                gc[0],
                [8.0, 1.0, (16 + 8 + 32) as f32, 2.0],
                [1.0, 1.0, 1.0, 1.0],
                gc[1],
                [0.0; 4],
                [COS_052, -SIN_052, SIN_052, COS_052],
                [4.0, 4.0, 0.0, 0.0],
                [0.0; 4],
                [0.0, 0.0, 12.0, 12.0],
                [0.0, 0.0, 1.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.0; 4],
                [0.0; 4],
            ]);
            offsets.push(off);
        }

        // 7E2. Hard-edged large rotated image (`flags = 16 | 128`, hits `large ? within : gridCorners` true arm)
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 20.0, 20.0],
                [0.0, 0.0, 20.0, 20.0],
                [7.0, 0.0, 0.0, 0.0],
                [COS_052, -SIN_052, SIN_052, COS_052],
                [4.0, 4.0, 10.0, 10.0],
                [0.0, 0.0, 8.0, 8.0],
                [0.0, 0.0, 20.0, 20.0],
                [0.0, 1.0, (16 + 128) as f32, 2.0],
                [1.0, 1.0, 1.0, 1.0],
                [0.0; 4],
                [0.0; 4],
                [COS_052, -SIN_052, SIN_052, COS_052],
                [4.0, 4.0, 10.0, 10.0],
                [0.0; 4],
                [0.0, 0.0, 8.0, 8.0],
                [0.0, 0.0, 1.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.0; 4],
                [0.0; 4],
            ]);
            offsets.push(off);
        }

        // 7F. Targeted sampleAt bilinear w == 256 wraparound
        {
            let off = texels.len() as u32;
            let uv_wrap = 1.4996f32 / 8.0;
            texels.extend_from_slice(&[
                [0.0, 0.0, 2.0, 2.0],
                [0.0, 0.0, 20.0, 20.0],
                [7.0, 0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 2.0, 2.0],
                [0.0, 0.0, 2.0, 2.0],
                [0.0, 1.0, 2.0, 2.0],
                [1.0, 1.0, 1.0, 1.0],
                [0.0; 4],
                [0.0; 4],
                [1.0, 0.0, 0.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.0; 4],
                [0.0, 0.0, 2.0, 2.0],
                [uv_wrap, uv_wrap, uv_wrap, uv_wrap],
                [0.0, 0.0, 0.0, 0.0],
                [0.0; 4],
                [0.0; 4],
            ]);
            offsets.push(off);
        }

        let mut batch = DrawBatch { record_offsets: offsets, layer: Some(layer_id), blend: BlendMode::Image, ..Default::default() };
        batch.image_slots = slots;
        let pkt = simple_packet(20, 20, texels, vec![batch], uploads);
        assert_packet_matches_shaders(&mut run, &pkt, "kind 7 (image rotated)");
    }

    // -------------------------------------------------------------------------
    // KIND 11 (kindGroup): non-resampled & resampled X/Y, s.a==0/1/partial (divRN),
    // plain (flags=0), tint (flags=1), corner mask (flags=2), gradient field (flags=4, gpu8Mul)
    // -------------------------------------------------------------------------
    {
        let mut texels = byte_float_texels();
        let mut offsets = Vec::new();
        let layer_id = TextureId(300);
        let mask_id = TextureId(301);
        let field_id = TextureId(302);
        let mut layer_bytes = make_pattern_premul_rgba8(8, 8, 0);
        layer_bytes[0..4].copy_from_slice(&[0, 0, 0, 0]);
        layer_bytes[4..8].copy_from_slice(&[200, 120, 60, 255]);
        layer_bytes[8..12].copy_from_slice(&[0, 50, 128, 128]);
        layer_bytes[12..16].copy_from_slice(&[127, 64, 33, 128]);

        let uploads = vec![
            rgba8_upload(layer_id, 8, 8, layer_bytes),
            TextureUpload {
                id: mask_id,
                revision: 1,
                format: TextureFormat::R32Float,
                levels: vec![TextureLevel { width: 8, height: 8, bytes: LevelBytes::Owned(make_r32_mask(8, 8)) }],
                class: TextureClass::Mask,
                tiled: None,
            },
            TextureUpload {
                id: field_id,
                revision: 1,
                format: TextureFormat::Rgba32Float,
                levels: vec![TextureLevel { width: 8, height: 8, bytes: LevelBytes::Owned(make_group_field(8, 8)) }],
                class: TextureClass::Field,
                tiled: None,
            },
        ];

        // 11A. Non-resampled plain (flags=0)
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 8.0, 8.0],
                [0.0, 0.0, 16.0, 16.0],
                [11.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 8.0, 8.0],
                [0.0, 200.0, 0.0, 0.0],
                [255.0, 255.0, 255.0, 0.0],
                [0.0; 4],
            ]);
            offsets.push(off);
        }
        // 11B. Non-resampled tinted (flags=1)
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [8.0, 0.0, 16.0, 8.0],
                [0.0, 0.0, 16.0, 16.0],
                [11.0, 0.0, 0.0, 0.0],
                [8.0, 0.0, 8.0, 8.0],
                [1.0, 220.0, 0.0, 0.0],
                [210.0, 180.0, 240.0, 0.0],
                [0.0; 4],
            ]);
            offsets.push(off);
        }
        // 11C. Resampled X & Y + corner mask + gradient field (flags = 2 | 4 | 8 | 16)
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 8.0, 8.0, 16.0],
                [0.0, 0.0, 16.0, 16.0],
                [11.0, 0.0, 0.0, 0.0],
                [0.0, 8.0, 8.0, 8.0],
                [(2 + 4 + 8 + 16) as f32, 255.0, 7.0, 15.0],
                [255.0, 255.0, 255.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
            ]);
            for i in 0..8usize {
                let w = if i == 0 { 0.0 } else { ((i * 37) % 256) as f32 };
                texels.push([i as f32, ((i + 1) % 8) as f32, w, 0.0]);
            }
            for j in 0..8usize {
                let w = if j == 0 { 0.0 } else { ((j * 59) % 256) as f32 };
                texels.push([j as f32, ((j + 1) % 8) as f32, w, 0.0]);
            }
            offsets.push(off);
        }

        let mut batch = DrawBatch { record_offsets: offsets, layer: Some(layer_id), blend: BlendMode::Image, ..Default::default() };
        batch.image_slots[0] = Some(mask_id);
        batch.image_slots[1] = Some(field_id);
        let pkt = simple_packet(16, 16, texels, vec![batch], uploads);
        assert_packet_matches_shaders(&mut run, &pkt, "kind 11 (group)");
    }

    // -------------------------------------------------------------------------
    // KIND 15 (kindTextQuad): modes 3 & 4, soft & hard edges, premul & straight,
    // selection modes 0, 1, 2, w==0 exact & bilinear & w==256 wraparound
    // -------------------------------------------------------------------------
    {
        let mut texels = byte_float_texels();
        let mut offsets = Vec::new();
        let glyph_id = TextureId(400);
        let img_id = TextureId(401);
        let mut glyph_bytes = vec![0u8; 8 * 8 * 4];
        for y in 0..8usize {
            for x in 0..8usize {
                let a = if x == 0 && y == 0 { 0 } else { ((x * 31 + y * 47 + 20) % 256) as u8 };
                glyph_bytes[(y * 8 + x) * 4 + 3] = a;
            }
        }
        let uploads = vec![
            rgba8_upload(glyph_id, 8, 8, glyph_bytes),
            rgba8_upload(img_id, 8, 8, make_pattern_rgba8(8, 8, 0)),
        ];

        // 15A. Mode 3 (glyph atlas), selection mode 1 (outside rect), soft edges, scaled+shifted
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 12.0, 12.0],
                [0.0, 0.0, 16.0, 16.0],
                [15.0, 0.0, 7.0, 0.0],
                [3.0, 210.0, 0.0, 0.0],
                [0x40_90_E0u32 as f32, 255.0, 0.0, 0.0],
                [1.0, 1.0, 0.0, 0.0],
                [4.0, 4.0, 7.0, 7.0],
                [0.9, 0.15, -0.15, 0.9],
                [0.0, 0.0, 2.0, 2.0],
                [8.0, 8.0, 0.0, 0.0],
            ]);
            offsets.push(off);
        }

        // 15B. Mode 4 premul (`rec(4).w = 0`), soft edges, selection mode 2 (inside rect), identity -> w==0 exact
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 16.0, 16.0],
                [0.0, 0.0, 16.0, 16.0],
                [15.0, 0.0, 7.0, 0.0],
                [4.0, 0.0, 0.0, 0.0],
                [0.0, 200.0, 0.0, 0.0],
                [2.0, 1.0, 0.0, 0.0],
                [8.0, 0.0, 15.0, 8.0],
                [1.0, 0.0, 0.0, 1.0],
                [0.0, 0.0, 8.0, 0.0],
                [8.0, 8.0, 0.0, 0.0],
            ]);
            offsets.push(off);
        }

        // 15C. Mode 4 straight (`rec(4).w = 1`), hard edges (`rec(4).z = 1`), selection mode 0, w==256 wraparound
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 8.0, 10.0, 16.0],
                [0.0, 0.0, 16.0, 16.0],
                [15.0, 0.0, 6.0, 0.0],
                [4.0, 0.0, 0.0, 0.0],
                [0.0, 230.0, 1.0, 1.0],
                [0.0; 4],
                [1.0, 0.0, 0.0, 1.0],
                [0.9996, 0.9996, 0.0, 8.0],
                [8.0, 8.0, 0.0, 0.0],
            ]);
            offsets.push(off);
        }

        let mut batch = DrawBatch { record_offsets: offsets, glyphs: Some(glyph_id), blend: BlendMode::Premultiplied, ..Default::default() };
        batch.image_slots[0] = Some(img_id);
        let pkt = simple_packet(16, 16, texels, vec![batch], uploads);
        assert_packet_matches_shaders(&mut run, &pkt, "kind 15 (text quad)");
    }

    // -------------------------------------------------------------------------
    // KIND 17 (kindSegment): smooth (negative segmentFloor + w==256 + v.a==0)
    // and sharp (W=257, N=129 hitting rest*512 >= edge true & false + texel.a==0 + tile offset)
    // -------------------------------------------------------------------------
    {
        let mut texels = byte_float_texels();
        let mut offsets = Vec::new();
        let scratch_id = TextureId(500);
        let mut scratch = make_pattern_premul_rgba8(12, 12, 0);
        // Zero (0,0) so 17A smooth (f=(-1,-1) -> clamped (0,0)) hits v.a==0, while (1,1) and (2,2)
        // stay visible so 17D verifies both `rest*512 >= edge` true and false pixels byte-for-byte.
        scratch[0..4].copy_from_slice(&[0, 0, 0, 0]);
        let uploads = vec![rgba8_upload(scratch_id, 12, 12, scratch)];

        // 17A. Smooth upscale (W=6, N=14 -> negative segmentFloor at P=0)
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 14.0, 14.0],
                [0.0, 0.0, 16.0, 16.0],
                [17.0, 0.0, 0.0, 0.0],
                [6.0, 6.0, 14.0, 14.0],
                [1.0, 0.0, 0.0, 0.0],
            ]);
            offsets.push(off);
        }
        // 17B. Smooth w.x == 256 and w.y == 256 wraparound (W=512, N=513 at P=(0,0))
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 2.0, 2.0],
                [0.0, 0.0, 16.0, 16.0],
                [17.0, 0.0, 0.0, 0.0],
                [512.0, 512.0, 513.0, 513.0],
                [1.0, 0.0, 0.0, 0.0],
            ]);
            offsets.push(off);
        }
        // 17C. Sharp with tile offset o=(1,1) (hits texel.a == 0 DISCARD and visible texels)
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 11.0, 11.0],
                [0.0, 0.0, 16.0, 16.0],
                [17.0, 0.0, 0.0, 0.0],
                [12.0, 12.0, 11.0, 11.0],
                [0.0, 1.0, 1.0, 0.0],
            ]);
            offsets.push(off);
        }
        // 17D. Sharp with W=257, N=129 (at P=(0,0): rest=257, 257*512=131584 >= edge=131582; at P=(1,1): rest=255 < edge)
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 2.0, 2.0],
                [0.0, 0.0, 16.0, 16.0],
                [17.0, 0.0, 0.0, 0.0],
                [257.0, 257.0, 129.0, 129.0],
                [0.0, 0.0, 0.0, 0.0],
            ]);
            offsets.push(off);
        }

        let batch = DrawBatch { record_offsets: offsets, layer: Some(scratch_id), blend: BlendMode::Premultiplied, ..Default::default() };
        let pkt = simple_packet(16, 16, texels, vec![batch], uploads);
        assert_packet_matches_shaders(&mut run, &pkt, "kind 17 (segment)");
    }

    // -------------------------------------------------------------------------
    // KIND 18 (kindLayer): untiled fast path + selection path + additive particles + empty discard
    // + tiled layer (whole.x > 0, in-bounds & out-of-bounds discard)
    // -------------------------------------------------------------------------
    {
        let mut texels = byte_float_texels();
        let mut offsets = Vec::new();
        let plain_id = TextureId(600);
        let tiled_id = TextureId(601);
        let mut tiled_bytes = vec![0u8; 32 * 34 * 4];
        tiled_bytes[0..4].copy_from_slice(&[0, 0, 0, 255]);
        tiled_bytes[4..8].copy_from_slice(&[1, 0, 0, 255]);
        tiled_bytes[32 * 4..32 * 4 + 4].copy_from_slice(&[1, 0, 0, 255]);
        tiled_bytes[(32 + 1) * 4..(32 + 1) * 4 + 4].copy_from_slice(&[0, 0, 0, 255]);
        let sheet = make_pattern_premul_rgba8(32, 16, 0);
        tiled_bytes[2 * 32 * 4..18 * 32 * 4].copy_from_slice(&sheet);

        let uploads = vec![
            rgba8_upload(plain_id, 8, 8, make_pattern_premul_rgba8(8, 8, 0)),
            rgba8_upload(tiled_id, 32, 34, tiled_bytes),
        ];

        // 18A. Untiled fast path (selection mode 0, includes empty & additive pixels)
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [0.0, 0.0, 8.0, 8.0],
                [0.0, 0.0, 24.0, 24.0],
                [18.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.0; 4],
            ]);
            offsets.push(off);
        }
        // 18B. Untiled with selection mode 1 (tests general path + selection reject)
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [8.0, 0.0, 16.0, 8.0],
                [0.0, 0.0, 24.0, 24.0],
                [18.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 0.0],
                [1.0, 1.0, 0.0, 0.0],
                [10.0, 2.0, 14.0, 6.0],
            ]);
            offsets.push(off);
        }
        // 18C. Tiled layer (whole = 20x20, quad 22x22 extends past whole for out-of-bounds DISCARD)
        {
            let off = texels.len() as u32;
            texels.extend_from_slice(&[
                [2.0, 2.0, 24.0, 24.0],
                [0.0, 0.0, 24.0, 24.0],
                [18.0, 20.0, 20.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0; 4],
            ]);
            offsets.push(off);
        }

        let mut batch = DrawBatch { record_offsets: offsets, blend: BlendMode::Premultiplied, ..Default::default() };
        batch.image_slots[0] = Some(plain_id);
        batch.image_slots[1] = Some(tiled_id);
        let pkt = simple_packet(24, 24, texels, vec![batch], uploads);
        assert_packet_matches_shaders(&mut run, &pkt, "kind 18 (layer)");
    }

    // -------------------------------------------------------------------------
    // COVERAGE ASSERTIONS: catch any newly added function or branch in either shader
    // -------------------------------------------------------------------------
    let vert_missed_funcs = vcov.uncovered_functions(&[]);
    assert!(
        vert_missed_funcs.is_empty(),
        "uber.vert.glsl has uncovered functions (update cpu.rs & cpu_shader_parity.rs): {vert_missed_funcs:?}"
    );
    let vert_missed_branches = vcov.uncovered_branches(&[], &[]);
    assert!(
        vert_missed_branches.is_empty(),
        "uber.vert.glsl has uncovered branches (update cpu.rs & cpu_shader_parity.rs): {vert_missed_branches:?}"
    );

    let frag_missed_funcs = fcov.uncovered_functions(DEAD_FRAG_FUNCTIONS);
    assert!(
        frag_missed_funcs.is_empty(),
        "uber.frag.glsl has uncovered functions (update cpu.rs & cpu_shader_parity.rs): {frag_missed_funcs:?}"
    );

    // Explicitly audited unreachable / defensive branches in `uber.frag.glsl`:
    // - `divRN` carry-out (`if#4:accept`, `mantissa == 0x1000000u`): mathematically unreachable for normal f32 mantissas
    // - `hardwareTexel` / `imageTexel` / `imageSize` `default` (out-of-range texture slot)
    // - `main` `default` (unknown record kind rejected by `cpu.rs::validate_record`)
    let audited_frag_skips: &[(&str, &str)] = &[
        ("divRN", "if#4:accept"),
        ("hardwareTexel", "switch#0:default"),
        ("imageTexel", "switch#0:default"),
        ("imageSize", "switch#0:default"),
        ("main", "switch#0:default"),
    ];
    let frag_missed_branches = fcov.uncovered_branches(DEAD_FRAG_FUNCTIONS, audited_frag_skips);
    assert!(
        frag_missed_branches.is_empty(),
        "uber.frag.glsl has uncovered branches (update cpu.rs & cpu_shader_parity.rs): {frag_missed_branches:?}"
    );
}
