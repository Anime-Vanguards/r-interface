//! Ordered native scene preparation; all raster operations are uber-shader records (packet.rs).
use super::{geometry::*, node_records::NodePart, packet::*};
use crate::{assets::AssetStore, scene::{SceneStore, layer_pass}};
use serde_json::Value;
use rustc_hash::FxHashMap;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
pub type DrawError = anyhow::Error;
/// What a raster job queued this frame computes, stored once it ran
type Queued<T> = std::sync::Arc<std::sync::OnceLock<std::sync::Arc<T>>>;
/// A raster for the image cache: key, layer placement, source, on probation (ImageCache::store_with)
type CachedImage = (String, i32, i32, std::sync::Arc<[u8]>, bool);

/// A text layer's texture drawn as a quad through a transform ([`DrawPreparer::text_quad`])
struct TextLayerQuad<'a> {
    /// Where the texture lands, before `transform`
    rect: Rect,
    texture: TextureId,
    /// The texture's size in texels
    size: [u32; 2],
    transform: Transform,
    clip: Option<[f64; 4]>,
    opacity: f64,
    /// The selection highlight's mode and rects (DrawPreparer::selection)
    selection_mode: u8,
    selection: &'a [[f64; 4]],
    hard_edges: bool,
    /// The texture holds straight colour (TextQuad::straight)
    straight: bool,
}

impl TextLayerQuad<'_> {
    /// Opaque, no selection, soft edges, premultiplied colour
    fn new(rect: Rect, texture: TextureId, size: [u32; 2], transform: Transform, clip: Option<[f64; 4]>) -> Self {
        Self { rect, texture, size, transform, clip, opacity: 1., selection_mode: 0, selection: &[], hard_edges: false, straight: false }
    }
}
use std::time::Instant;

/// A transform followed by a text quad's shear (TextQuad::shear: local x moved by skew x (pivot - y))
#[cfg(test)]
mod magnified_tests {
    /// A text layer made at the glyph scale is drawn k times as large, its selection and synthetic-italic pivot with it
    #[test]
    fn a_magnified_layer_keeps_its_texels() {
        let mut q = super::super::text::layer_quad(super::super::text::TextLayout { x: 2.0, y: 3.0, w: 10.0, h: 5.0, width: 10, height: 5, pixels: super::super::text::Pixels::of(10, 5).unwrap() }, std::sync::Arc::from(vec![0u8; 200]));
        q.selection_rects = vec![[1.0, 1.0, 4.0, 2.0]];
        q.shear = Some([0.25, 7.0]);
        let big = super::magnified(q.clone(), 6.0);
        assert_eq!((big.x, big.y, big.w, big.h, big.width, big.height), (12.0, 18.0, 60.0, 30.0, 10, 5));
        assert_eq!(big.selection_rects, vec![[6.0, 6.0, 24.0, 12.0]]);
        assert_eq!(big.shear, Some([0.25, 42.0]));
        let same = super::magnified(q, 1.0);
        assert_eq!((same.x, same.w, same.width), (2.0, 10.0, 10));
    }
}
fn sheared(m: Transform, [skew, pivot]: [f64; 2]) -> Transform {
    multiply(m, [1., 0., -skew, 1., skew * pivot, 0.])
}
/// A text layer made at the text's scale, drawn `k` times as large (`--glyph-scale`: its image magnified, sampled
/// bilinearly by the resampled-quad path); itself when `k` is 1
fn magnified(mut q: super::text::TextQuad, k: f64) -> super::text::TextQuad {
    if k == 1. {
        return q;
    }
    q.x *= k;
    q.y *= k;
    q.w *= k;
    q.h *= k;
    for rect in &mut q.selection_rects {
        *rect = rect.map(|v| v * k);
    }
    q.shear = q.shear.map(|[skew, pivot]| [skew, pivot * k]);
    q
}
/// Per-prepare CPU timings. Categories are exclusive; upload_ms is a nested diagnostic
/// included in the drawing category that requested the upload. Counts describe actual work.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct DrawStats {
    pub total_ms: f64,
    pub background_ms: f64,
    pub images_ms: f64,
    pub text_ms: f64,
    pub strokes_ms: f64,
    pub shadows_ms: f64,
    pub groups_ms: f64,
    pub scrollbars_ms: f64,
    pub node_cache_ms: f64,
    /// Layers rasterized together at the end of prepare (DrawPreparer::run_pending)
    pub deferred_raster_ms: f64,
    pub other_ms: f64,
    /// Diagnostic subdivisions of other_ms; do not add them to the exclusive categories.
    pub setup_ms: f64,
    pub finalize_ms: f64,
    pub record_capture_ms: f64,
    pub record_insert_ms: f64,
    pub upload_ms: f64,
    pub backgrounds: u64,
    pub images: u64,
    pub texts: u64,
    pub strokes: u64,
    pub shadows: u64,
    pub groups: u64,
    pub scrollbars: u64,
    pub node_cache_hits: u64,
    pub node_cache_misses: u64,
    pub nodes_prepared: u64,
    pub upload_cache_hits: u64,
    pub record_texels: usize,
    pub instances: usize,
    pub batches: usize,
    pub passes: usize,
    /// Layer bytes presented to the upload cache, plus newly generated group fields.
    /// This measures output volume, not every intermediate sampler or mip operation.
    pub pixel_bytes_processed: u64,
    pub texture_upload_bytes: u64,
    pub texture_uploads: usize,
    /// The uploads' bytes by what they hold (packet.rs TextureClass::NAMES), and what the same uploads were before
    /// their layers were tiled (tiles.rs)
    pub upload_bytes_by_class: [u64; TextureClass::COUNT],
    pub whole_bytes_by_class: [u64; TextureClass::COUNT],
    /// Layers uploaded tiled, and tiled layers uploaded whole again (a record read one other than as a layer)
    pub tiled_layers: u64,
    pub untiled_layers: u64,
    /// Tiling the layers and writing their sizes to the layer records (tile_layers; part of other_ms)
    pub tile_ms: f64,
    /// The packet's intermediate targets, and the textures they share (RenderPacket::pool_targets)
    pub targets: PooledTargets,
    pub retained_texture_bytes: usize,
    pub retained_record_bytes: usize,
    pub group_field_bytes: usize,
    /// The scene was the last packet's: nothing was prepared (RenderPacket::unchanged)
    pub unchanged: bool,
    /// Records dropped as drawing nothing (clipped out or off the target), and layers not rasterized
    /// because only such records asked for them
    pub culled_records: u64,
    /// Display-list hits taken by id without reading the node (unchanged since last frame's scene)
    pub retained_walk_hits: u64,
    /// Nodes not prepared as lying wholly outside their clip (node_offscreen)
    pub offscreen_nodes: u64,
    /// Nodes whose scene node differs from the last prepared scene's (added, removed or replaced)
    pub changed_nodes: u64,
    /// The asset revision or fonts changed since the last packet (text and image records were dropped)
    pub assets_changed: bool,
    /// Unchanged nodes were taken from last frame's display list by id (no exact shadow boxes, same assets)
    pub walk_retained: bool,
    /// Exactly blended shadow parts this frame (exact_shadow_boxes)
    pub exact_shadows: usize,
    /// Deferred rasters by kind: text, stroke, fill, shadow, other image-cache layer, other
    pub raster_counts: [u64; 6],
    pub raster_pixels: [u64; 6],
    /// Diagnostics: the draw-order walk, draw_node calls in it, and nodes prepared from scratch in those
    pub walk_ms: f64,
    pub draw_node_ms: f64,
    pub prepared_node_ms: f64,
    pub skipped_rasters: u64,
    /// Node records reused from last frame's display list (also counted in node_cache_hits)
    pub display_list_hits: u64,
    pub text_cache_hits: u64,
    /// Text layers found by the node's text itself (text::TextLayerCache)
    pub text_node_hits: u64,
    pub text_cache_misses: u64,
    pub text_cache_bytes: usize,
    pub image_cache_bytes: usize,
    pub source_texture_bytes: usize,
    pub image_cache_stats: super::images::ImageCacheStats,
    /// Texts drawn without their glyphs this frame, none on the way ([`DrawPreparer::skipping_failed_text`]), and the
    /// first one's error
    pub texts_failed: u64,
    pub text_error: Option<String>,
}
impl DrawStats {
    pub(crate) fn category_ms(&self) -> f64 {
        self.background_ms
            + self.images_ms
            + self.text_ms
            + self.strokes_ms
            + self.shadows_ms
            + self.groups_ms
            + self.scrollbars_ms
            + self.node_cache_ms
            + self.deferred_raster_ms
    }
}

/// A scroll bar's thumb length (GUI px) along a window of `visible` px over a canvas of `canvas`, thickness `t`. Measured
/// (fixtures/image-probe-scroll.luau): max(2t + 1, round(visible^2 / canvas)). A vertical bar's window shorter than that
/// least thumb, or negative, keeps the whole least thumb, at the window's start whatever the scroll, over the border and
/// the other bar (a 0.747 client; fixtures/image-probe-scroll-tiny.luau: t 4 on a 3, 5 or 8 px window is 9 long,
/// scrolled to the end it stays at 0; -tiny2.luau: windows of -4 to 1 px). A horizontal bar's thumb is no longer than its
/// window, or than a negative window's size (-tiny4.luau: t 7 on 3 to 14 px windows, at the start and the end;
/// -tiny2.luau: windows of -4 to -2 px are 4 to 2 long).
fn bar_thumb(visible: f64, canvas: f64, t: f64, horizontal: bool) -> f64 {
    let thumb = (2. * t + 1.).max(snap(visible * (visible / canvas).min(1.)));
    if horizontal { thumb.min(visible.abs()) } else { thumb }
}

/// The opacity a ScrollingFrame's bars are drawn at, by the frame's longer side `length` and the bar's thickness `t`
/// (GUI px): none up to 2t, then 1.52 (1 - e^(-0.8 u)) with u = (length - 2t) / t, full from u = 1.34. Measured in a
/// 0.747 client (fixtures/image-probe-scroll-tiny2.luau, -tiny3.luau: thickness 4, 7 and 12, 16 levels fitted within 1
/// of 255, 100 cells; the same at 1x and 1.5x and at 0.2, 0.5 and 2 s, times ScrollBarImageTransparency): a 7 px bar on a
/// 16 x 12 frame is 80 / 255, on 20 x 12 (or 20 x 20) 192 / 255, on 14 x 12 or 12 x 12 not drawn, on 4 x 40 full.
fn scroll_bar_opacity(length: f64, t: f64) -> f64 {
    if t <= 0. {
        return 1.;
    }
    let u = (length - 2. * t) / t;
    if u <= 0. { 0. } else { (1.52 * (1. - (-0.8 * u).exp())).min(1.) }
}

/// A touch device's scroll bar thumb while the canvas is past an edge (`pos` outside 0..`range`): round(thumb (1 - past /
/// 100)), no shorter than 2t + 1 (it stays against that edge). Measured in 0.747 touch clients (P6e): 11 cases, windows of
/// 150, 300 and 450 px, e.g. a 90 px thumb is 72 px 20.497 px past the top and 76 px 15.64 px past the bottom.
fn touch_thumb(thumb: f64, t: f64, visible: f64, pos: f64, range: f64) -> f64 {
    let past = (-pos).max(pos - range).max(0.);
    if past == 0. {
        return thumb;
    }
    visible.min((2. * t + 1.).max(snap(thumb * (1. - past / 100.))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    /// Scroll bars of frames about as small as their bar, against a 0.747 client (fixtures/image-probe-scroll-tiny*.luau,
    /// white caps over black): the bar's level by the frame's longer side and the thickness, and the thumb's length
    #[test]
    fn small_frames_fade_their_scroll_bars_and_keep_the_least_thumb() {
        for (length, t, client) in [(14., 7., 0.), (15., 7., 42.), (16., 7., 80.), (20., 7., 192.), (22., 7., 232.), (24., 7., 255.), (40., 7., 255.), (12., 7., 0.), (10., 4., 128.), (13., 4., 246.), (30., 12., 128.), (26., 12., 49.), (34., 12., 188.)] {
            let level = (scroll_bar_opacity(length, t) * 255.).round();
            assert!((level - client).abs() <= 1., "{length} {t}: {level} where the client draws {client}");
        }
        // a vertical bar keeps its least thumb in a short or negative window; a horizontal one is no longer than its window
        assert_eq!(bar_thumb(5., 300., 4., false), 9.);
        assert_eq!(bar_thumb(-4., 7., 7., false), 15.);
        assert_eq!(bar_thumb(8., 300., 7., true), 8.);
        assert_eq!(bar_thumb(-3., 4., 7., true), 3.);
        assert_eq!(bar_thumb(300., 1000., 12., false), 90.);
        // a thumb of half a pixel, by the lengths a script reads at two places (ui-draw/scroll-thumb-ties-3, bars 7_4 to 7_6)
        assert_eq!([(59.9999695, 159.999969), (60., 160.), (60.0000305, 160.000031)].map(|(window, canvas)| bar_thumb(window, canvas, 3., false)), [22., 23., 23.]);
    }
    /// The thumb of a touch device's scroll bar past an edge, against a client's captures (P6e: the length between the
    /// thumb's half-coverage edges plus the 11 px its caps leave clear): (window, canvas, CanvasPosition, client thumb)
    #[test]
    fn a_touch_thumb_shrinks_past_an_edge_like_a_client() {
        for (window, canvas, pos, client) in [
            (150., 450., -5.0, 48.),
            (150., 450., -10.248, 45.),
            (150., 450., -21.245, 39.),
            (300., 900., -8.029, 92.),
            (300., 900., -15.640, 84.),
            (450., 1350., -5.0, 143.),
            (450., 1350., -13.342, 130.),
            (450., 1350., -28.345, 107.),
            (300., 1000., -20.497, 72.),
            (300., 1000., 720.497, 72.),
            (300., 1000., 715.640, 76.),
            (300., 3000., -10.611, 27.),
            (300., 3000., -29.730, 25.),
            (300., 3000., -86.223, 25.),
            (300., 3000., 2710.611, 27.),
            (300., 3000., 1000.0, 30.),
        ] {
            let thumb = 25f64.max(snap(window * window / canvas));
            assert_eq!(touch_thumb(thumb, 12., window, pos, canvas - window), client, "{window} {canvas} {pos}");
        }
    }
    fn test_assets() -> AssetStore {
        AssetStore::new(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap(), true)
    }
    /// The packet of a scene of `nodes` (all drawn, in order) in a `viewport` at scale 1
    fn prepared(viewport: [u32; 2], nodes: serde_json::Value) -> RenderPacket {
        let draw: Vec<u64> = nodes.as_array().unwrap().iter().map(|node| node["id"].as_u64().unwrap()).collect();
        let mut scene = SceneStore::default();
        scene.apply(&json!({"viewport":{"width":viewport[0],"height":viewport[1],"scale":1},"nodes":nodes,"layers":[{"draw":draw}],"fonts":[],"images":[]})).unwrap();
        let assets = AssetStore::new(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap(), true);
        DrawPreparer::new().prepare(&scene, &assets).unwrap()
    }
    fn uploads_fit_a_texture(packet: &RenderPacket) -> bool {
        packet.textures.iter().all(|t| t.levels.iter().all(|l| l.width <= MAX_TEXTURE_SIDE && l.height <= MAX_TEXTURE_SIDE))
    }
    /// GuiObject.BackgroundTransparency: "If this property is set to 1, neither the background nor the border will render"
    /// (the docs' GuiObject)
    #[test]
    fn a_clear_background_draws_no_border() {
        let batches = |transparency: f64| {
            let packet = prepared([64, 64], json!([{"id":1,"rect":[16,16,32,32],"bg":{"color":[1,1,1],"transparency":transparency},
                "border":{"size":4,"color":[0,0,0],"mode":"Outline"}}]));
            packet.passes.iter().map(|pass| pass.batches.len()).sum::<usize>()
        };
        assert!(batches(0.) > 0 && batches(0.5) > 0);
        assert_eq!(batches(1.), batches_of_nothing());
    }
    fn batches_of_nothing() -> usize {
        prepared([64, 64], json!([{"id":1,"rect":[16,16,32,32]}])).passes.iter().map(|pass| pass.batches.len()).sum()
    }
    /// A Path2D's rect is GetBoundingRect's box of its end points: fixtures/path2d-curves.luau's loop has both
    /// end points at y = 660 and its handles carry the curve up to about 465, so in a 640 px viewport the client
    /// draws its top half (2,216 px at 1x, 8,928 at 2x) where r-interface culled the whole path by that rect.
    #[test]
    fn a_path_is_culled_by_where_its_stroke_reaches_not_by_its_rect() {
        let path = |y: f64, handle: f64| {
            json!({"id": 1, "rect": [477.5, y - 2.5, 145, 5], "path2d": {"origin": [477.5, y - 2.5], "segments": [[480, y, 880, handle, 220, handle, 620, y]], "thickness": 4, "color": [1, 1, 1]}})
        };
        for scale in [1.0, 1.5, 2.0, 3.0] {
            let [width, height] = [960.0, 640.0].map(|value: f64| (value * scale) as u32);
            assert!(!node_offscreen(&path(660.0, 400.0), scale, width, height), "the loop at {scale}x");
            assert!(node_offscreen(&path(700.0, 690.0), scale, width, height), "a path wholly below at {scale}x");
        }
    }
    /// A rounded bar wider than a texture can be and a few pixels tall (a progress bar on a wide screen, 9255 x 5 px as
    /// reported): its layer was the whole rect, as for every rect under 65536 px, and the GPU refused it ("Invalid
    /// texture extent 9255x5"), so nothing was drawn. Its layer is the part that shows, the same pixels as a narrower
    /// bar's there, also under a ScrollingFrame's clip.
    #[test]
    fn a_rounded_frame_wider_than_a_texture_draws_the_part_that_shows() {
        let bar = |w: u32, h: u32| json!({"id":1,"rect":[-200,100,w,h],"bg":{"color":[0,0,0],"transparency":0.45},"corner":2.5});
        let layer = |packet: &RenderPacket| {
            assert_eq!(packet.textures.len(), 1, "one layer");
            super::super::tiles::whole(&packet.textures[0])
        };
        for (w, h) in [(9255, 5), (12340, 5), (9255, 4), (12340, 6), (8193, 5)] {
            let packet = prepared([400, 200], json!([bar(w, h)]));
            assert!(uploads_fit_a_texture(&packet), "{w}x{h}");
            assert_eq!(layer(&packet).0, 400, "{w}x{h}: the 400 px that show");
        }
        // Where it shows, its pixels are those of an 8000 px bar (one layer of the whole rect), 200 px in
        let (_, h, wide) = layer(&prepared([400, 200], json!([bar(9255, 5)])));
        let (narrow_w, _, narrow) = layer(&prepared([400, 200], json!([bar(8000, 5)])));
        assert_eq!(narrow_w, 8000);
        for row in 0..h as usize {
            let shown = &wide[row * 400 * 4..(row + 1) * 400 * 4];
            let start = (row * 8000 + 200) * 4;
            assert_eq!(shown, &narrow[start..start + 400 * 4], "row {row}");
        }
        // Inside a ScrollingFrame's clip
        let mut clipped = bar(9255, 5);
        clipped["clip"] = json!([50, 50, 300, 100]);
        let packet = prepared([400, 200], json!([clipped]));
        assert!(uploads_fit_a_texture(&packet));
        assert_eq!(layer(&packet).0, 300);
    }
    /// A Path2D longer than a texture can be wide: a straight path 3,000 logical px long at 3x (9,003 x 77 px) failed
    /// the draw ("Invalid texture extent 9003x77") where a client draws the line across the screen. Its layer is the
    /// part that shows, with the pixels the whole stroke has there, also under a clip; a path wholly off the screen
    /// draws nothing.
    #[test]
    fn a_path_longer_than_a_texture_draws_the_part_that_shows() {
        let path = |from: f64, to: f64, y: f64| {
            json!({"id": 1, "rect": [from, y - 2.5, to - from, 5], "path2d": {"origin": [from, y - 2.5], "segments": [[from, y, to, y]], "thickness": 4, "color": [1, 1, 1]}})
        };
        let layer = |packet: &RenderPacket| {
            assert_eq!(packet.textures.len(), 1, "one layer");
            super::super::tiles::whole(&packet.textures[0])
        };
        for (from, to) in [(-1000.0, 8100.0), (-3000.0, 9000.0), (-20000.0, 20000.0), (100.0, 9000.0)] {
            let packet = prepared([400, 200], json!([path(from, to, 100.25)]));
            assert!(uploads_fit_a_texture(&packet), "{from}..{to}");
            let (w, h, bytes) = layer(&packet);
            assert!(w <= 400 && h < 20, "{from}..{to}: {w}x{h}");
            assert!(bytes.chunks_exact(4).any(|pixel| pixel[3] == 255), "{from}..{to}: drawn");
        }
        // Where it shows, its pixels are those of a path a texture holds (the same mesh from the same pixel grid)
        let (w, h, wide) = layer(&prepared([400, 200], json!([path(-1000.0, 8100.0, 100.25)])));
        let (narrow_w, narrow_h, narrow) = layer(&prepared([400, 200], json!([path(-1000.0, 6000.0, 100.25)])));
        assert_eq!((w, h), (400, narrow_h));
        for row in 0..h as usize {
            let start = (row * narrow_w as usize + 1000) * 4;
            assert_eq!(&wide[row * 400 * 4..(row + 1) * 400 * 4], &narrow[start..start + 400 * 4], "row {row}");
        }
        // Under a clip, and wholly below the screen
        let mut clipped = path(-1000.0, 8100.0, 100.25);
        clipped["clip"] = json!([50, 50, 300, 150]);
        assert_eq!(layer(&prepared([400, 200], json!([clipped]))).0, 300);
        assert!(prepared([400, 200], json!([path(-1000.0, 8100.0, 400.0)])).textures.is_empty());
    }
    /// Whatever sizes a file gives a stroke, its layer is at most 2 px larger than the canvas on each side, every number the GPU gets
    /// is finite, and no sum of them panics
    #[test]
    fn a_stroke_of_any_size_stays_on_the_canvas() {
        let mut layers = 0;
        for (size, thickness, offset) in [[0., 0.], [0., 20.], [30., 20.], [1e30, 20.]].into_iter().flat_map(|size| {
            [3., 40., 1e30, 1e300].into_iter().flat_map(move |t| [0., -2., 6., -1e30, 1e30, -1e308, 1e308].map(|offset| (size, t, offset)))
        }) {
            let mut nodes = Vec::new();
            for (joins, position) in ["Round", "Miter", "Bevel"].into_iter().flat_map(|j| ["Outer", "Center", "Inner"].map(|p| (j, p))) {
                for (corner, gradient, matrix) in [0., 5., 1e30].into_iter().flat_map(|c| [(c, false, false), (c, true, false), (c, false, true), (c, true, true)]) {
                    let mut stroke = json!({"thickness":thickness,"borderOffset":offset,"color":[1,1,1],"position":position,"joins":joins});
                    if gradient {
                        stroke["gradient"] = json!({"color":[[0,1,0,0],[1,0,1,0]],"rotation":30});
                    }
                    let mut node = json!({"id":nodes.len() + 1,"rect":[12,9,size[0],size[1]],"corner":corner,"strokes":[stroke]});
                    if matrix {
                        node["matrix"] = json!([0.8, 0.6, -0.6, 0.8, 15, -9]);
                    }
                    nodes.push(node);
                }
            }
            let packet = prepared([48, 40], Value::Array(nodes));
            assert!(packet.texels.iter().flatten().all(|v| v.is_finite()), "{size:?} {thickness} {offset}");
            for level in packet.textures.iter().flat_map(|texture| &texture.levels) {
                assert!(level.width <= 52 && level.height <= 44, "{size:?} {thickness} {offset}: {} x {}", level.width, level.height);
                layers += 1;
            }
        }
        assert!(layers > 1000, "{layers}");
    }
    /// A frame whose size lies just below 0 and snaps to 0 has the strokes of one of size 0
    #[test]
    fn a_size_just_below_0_has_the_strokes_of_0() {
        let mut drawn = 0;
        for (joins, position) in ["Round", "Miter", "Bevel"].into_iter().flat_map(|j| ["Outer", "Center", "Inner"].map(|p| (j, p))) {
            let [below, zero] = [-0.3, 0.].map(|width| {
                let stroke = json!({"thickness":6,"color":[1,1,1],"position":position,"joins":joins});
                let packet = prepared([48, 40], json!([{"id":1,"rect":[12,9,width,20],"corner":5,"strokes":[stroke]}]));
                let pixels: Vec<Vec<u8>> = packet.textures.iter().flat_map(|t| t.levels.iter().map(|l| l.bytes.to_vec())).collect();
                (packet.texels, pixels)
            });
            assert!(below == zero, "{joins} {position}");
            drawn += zero.1.iter().flatten().filter(|v| **v > 0).count();
        }
        assert!(drawn > 1000, "{drawn}");
    }
    /// An Inner stroke far thicker than its square frame, or infinitely thick in float32, has the four bars of one that is only
    /// too thick: each keeps the frame's side that it starts from, and all end at the same place past the canvas
    #[test]
    fn a_far_too_thick_strokes_bars_keep_the_frames_sides() {
        let texels = |thickness: f64, turned: bool| {
            let mut node = json!({"id":1,"rect":[12,9,30,20],"strokes":[{"thickness":thickness,"color":[1,1,1],"position":"Inner"}]});
            if turned {
                node["matrix"] = json!([0.8, 0.6, -0.6, 0.8, 15, -9]);
            }
            prepared([48, 40], json!([node])).texels
        };
        let plain = texels(1e6, false);
        for bar in [[12., -4096., 4144., 9.], [42., 9., 4144., 4136.], [-4096., 29., 42., 4136.], [-4096., -4096., 12., 29.]] {
            assert!(plain.contains(&bar), "{bar:?}");
        }
        for thickness in [1e18, 1e30, 1e300] {
            assert!(texels(thickness, false) == plain, "{thickness}");
            assert!(texels(thickness, true) == texels(1e6, true), "{thickness} turned");
        }
    }
    /// A label with a text glow draws its rich-text marks before the glow and the rest of its text after it
    /// (fixtures/shadow-probe-glow-marks.luau's mark cell: Studio's glow tints the mark): the marks alone (every fill,
    /// stroke and line clear, no selection) and the text without them; a label without a glow, or without marks,
    /// draws them with its glyphs
    #[test]
    fn marks_lie_under_a_text_glow() {
        let label = |shadows: serde_json::Value, mark: serde_json::Value| {
            json!({"id":1,"rect":[0,0,100,40],"shadows":shadows,"strokes":[{"mode":"Contextual","thickness":2}],"selection":{"rects":[[0,0,4,4]]},
                "text":{"transparency":0,"runs":[{"mark":mark,"stroke":{"thickness":1},"underline":true},{}],"lines":[]}})
        };
        let glow = json!([{"mode":"Text","blur":8}]);
        let (marks, rest) = marks_under_glow(&label(glow.clone(), json!({"color":[0,1,0]}))).expect("split");
        assert_eq!(marks["text"]["transparency"], 1.0);
        assert_eq!(marks["strokes"], json!([]));
        assert!(marks["text"]["runs"][0].get("stroke").is_none() && marks["text"]["runs"][0]["mark"].is_object());
        assert!(marks.get("selection").is_none());
        assert!(rest["text"]["runs"][0].get("mark").is_none() && rest["text"]["runs"][0]["stroke"].is_object());
        assert_eq!(rest["selection"], json!({"rects":[[0,0,4,4]]}));
        assert!(marks_under_glow(&label(json!([]), json!({"color":[0,1,0]}))).is_none(), "no glow");
        assert!(marks_under_glow(&label(json!([{"mode":"Outer","blur":8}]), json!({"color":[0,1,0]}))).is_none(), "an outer shadow");
        assert!(marks_under_glow(&label(json!([{"mode":"Text","blur":8,"transparency":1}]), json!({"color":[0,1,0]}))).is_none(), "a clear glow");
        assert!(marks_under_glow(&label(glow.clone(), json!(null))).is_none(), "no mark");
        assert!(marks_under_glow(&label(glow, json!({"color":[0,1,0],"transparency":1}))).is_none(), "a clear mark");
    }
    /// The other layers made the size of an element: a UIGradient's border and its turned fill, a UIShadow and one its
    /// frame cuts, each on a frame wider than a texture can be, keep only the part that shows
    #[test]
    fn borders_and_shadows_wider_than_a_texture_keep_the_part_that_shows() {
        let wide = |extra: serde_json::Value| {
            let mut node = json!({"id":1,"rect":[-200,100,9255,20],"bg":{"color":[1,1,1]}});
            for (key, value) in extra.as_object().unwrap() {
                node[key] = value.clone();
            }
            node
        };
        for (what, node) in [
            ("gradient border", wide(json!({"border":{"size":1,"color":[0,0,0]},"gradient":{"color":[[0,1,0,0],[1,0,1,0]]}}))),
            ("shadow", wide(json!({"shadows":[{"blur":4,"color":[0,0,0]}]}))),
            ("hard shadow", wide(json!({"shadows":[{"color":[0,0,0],"spread":[8,8]}]}))),
            ("cut shadow", wide(json!({"corner":4,"shadows":[{"blur":4,"color":[0,0,0],"behind":false}]}))),
            ("inset shadow", wide(json!({"corner":4,"shadows":[{"blur":4,"color":[0,0,0],"inset":true}]}))),
            ("turned shadow", wide(json!({"matrix":[0.99824,0.0593,-0.0593,0.99824,6.875,-11.6664],"shadows":[{"blur":4,"color":[0,0,0]}]}))),
            // (turned 3.4 degrees about its own (400, 10))
            ("turned gradient", wide(json!({"corner":4,"matrix":[0.99824,0.0593,-0.0593,0.99824,6.875,-11.6664],"gradient":{"color":[[0,1,0,0],[1,0,1,0]]}}))),
        ] {
            let packet = prepared([400, 200], json!([node]));
            assert!(!packet.textures.is_empty(), "{what}: drawn");
            assert!(uploads_fit_a_texture(&packet), "{what}: {:?}", packet.textures.iter().map(|t| (t.levels[0].width, t.levels[0].height)).collect::<Vec<_>>());
        }
    }
    /// Play's preparer draws the frame without a text whose glyphs are missing and counts it; a render's still fails.
    #[test]
    fn a_text_missing_its_glyphs_skips_itself_not_the_frame() {
        let mut scene = SceneStore::default();
        scene.apply(&json!({"viewport":{"width":100,"height":50,"scale":1},"fonts":[{"file":"intentionally-unavailable-font.ttf"}],"nodes":[{"id":1,"rect":[0,0,40,20],"bg":{"color":[1,0,0]}},{"id":2,"rect":[0,0,40,20],"text":{"weight":400,"color":[1,1,1],"lines":[{"glyphs":[[0,41,0,18]]}]}}],"layers":[{"draw":[1,2]}],"images":[]})).unwrap();
        let assets = AssetStore::new(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap(), true);
        assert_eq!(assets.pending_count(), 0);
        let error = DrawPreparer::new().prepare(&scene, &assets).expect_err("a render's frame fails on a text without its glyphs");
        assert!(format!("{error:#}").contains("missing shaped glyph 0|18|41|0"), "{error:#}");
        let mut preparer = DrawPreparer::new().skipping_failed_text(true);
        let packet = preparer.prepare(&scene, &assets).expect("play's frame draws the rest");
        assert!(!packet.texels.is_empty(), "the fill is drawn");
        assert_eq!(preparer.last_stats().texts_failed, 1);
        assert!(preparer.last_stats().text_error.as_deref().is_some_and(|error| error.contains("missing shaped glyph 0|18|41|0")));
    }
    #[test]
    fn the_texture_limit_is_the_devices() {
        assert_eq!(MAX_TEXTURE_SIDE, wgpu::Limits::default().max_texture_dimension_2d);
    }
    #[test]
    fn gradient_border_outer_half_pixel_ties_round_down() {
        let mut scene = SceneStore::default();
        scene.apply(&json!({"viewport":{"width":300,"height":200,"scale":1.5},"nodes":[{"id":1,"rect":[0,0,240,120],"bg":{"color":[1,1,1]},"border":{"size":1,"color":[0,0,0]},"gradient":{"color":[[0,1,0,0],[1,0,1,0]]}}],"layers":[{"draw":[1]}],"fonts":[],"images":[]})).unwrap();
        let assets = test_assets();
        let packet = DrawPreparer::new().prepare(&scene, &assets).unwrap();
        assert_eq!(packet.texels[64], [-2., -2., 361., 181.]);
    }
    #[test]
    fn a_fill_whose_rotation_cancels_is_drawn_on_snapped_edges() {
        // fixtures/image-probe-translated Holder7.Fill: a frame turned back by -90 in a holder turned 90 has
        // the matrix of a translation, and its edges at 943.5 and 526.5 device px round up as an unturned
        // frame's do, where a turned quad keeps its left and top ties and leaves the right and bottom out
        let draw = |node: serde_json::Value| {
            let mut scene = SceneStore::default();
            scene.apply(&json!({"viewport":{"width":1200,"height":900,"scale":1.5},"nodes":[node],"layers":[{"draw":[1]}],"fonts":[],"images":[]})).unwrap();
            let assets = test_assets();
            DrawPreparer::new().prepare(&scene, &assets).unwrap().texels[64]
        };
        let turned = draw(json!({"id":1,"rect":[611,491,70,30],"matrix":[1,0,0,1,18,-140],"bg":{"color":[1,1,1]}}));
        let plain = draw(json!({"id":1,"rect":[629,351,70,30],"bg":{"color":[1,1,1]}}));
        assert_eq!(plain, [944., 527., 1049., 572.]);
        assert_eq!(turned, plain);
    }
    /// A whole turn (`turned`: AbsoluteRotation 360, its matrix a translation's) is drawn as a turned quad, a pixel centre on
    /// its left or top edge in, on its right or bottom edge out, where an unturned frame's edges round half up (sim client
    /// 0.747, fixtures/rotation-probe-whole.luau at 1.5x: a frame at 184.5 px starts at 184, an unturned one at 185)
    #[test]
    fn a_whole_turn_is_drawn_as_a_turned_quad() -> anyhow::Result<()> {
        let _slot = crate::test_gpu::slot();
        let mut gpu = pollster::block_on(super::super::gpu::GpuRenderer::headless())?;
        let assets = AssetStore::new(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap(), true);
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
    #[test]
    fn a_turned_frame_keeps_its_gradients_steps() {
        // fixtures/gradient-probe-turned.luau: black to white on a frame turned 180 degrees runs right to
        // left in the 256 steps and squared colours of an unturned frame (the pixel half a percent in is
        // 255 / 16, not 1), without a fringe
        let mut scene = SceneStore::default();
        scene.apply(&json!({"viewport":{"width":200,"height":40,"scale":1},"nodes":[{"id":1,"rect":[10,10,100,10],"matrix":[-1,0,0,-1,120,30],"bg":{"color":[1,1,1]},"gradient":{"color":[[0,0,0,0],[1,1,1,1]]}}],"layers":[{"draw":[1]}],"fonts":[],"images":[]})).unwrap();
        let assets = test_assets();
        let packet = DrawPreparer::new().prepare(&scene, &assets).unwrap();
        let pixels = &packet.textures[0].levels[0].bytes;
        assert_eq!(pixels.len(), 100 * 10 * 4);
        assert!(pixels.chunks_exact(4).all(|p| p[3] == 255));
        assert!((253..=254).contains(&pixels[0]), "{}", pixels[0]);
        assert!((180..=182).contains(&pixels[49 * 4]), "{}", pixels[49 * 4]);
        assert!((15..=16).contains(&pixels[99 * 4]), "{}", pixels[99 * 4]);
    }
    /// A rounded frame, a border that leaves its fill no room and a border stroke, turned a quarter, show the colours they
    /// show unturned (a level apart at most: the dither stays on the screen's pixels), for every Type, Scale and TileMode.
    /// Turned, they had a gradient of their own: colours mixed without squaring (128 halfway from white to black, not
    /// 180), always linear at Scale 1, clamped
    #[test]
    fn a_turned_shape_keeps_the_gradient_it_has_unturned() {
        // Turned a quarter about its centre (100, 80), a pixel centre lands on a pixel centre
        let quarter = json!([0, 1, -1, 0, 180, -20]);
        let layer = |mut node: serde_json::Value, matrix: Option<&serde_json::Value>| {
            node["id"] = json!(1);
            node["rect"] = json!([40, 40, 120, 80]);
            if let Some(matrix) = matrix {
                node["matrix"] = matrix.clone();
            }
            let packet = prepared([220, 180], json!([node]));
            assert_eq!(packet.textures.len(), 1, "{node}: one layer, shaded from the gradient's field");
            let (w, h, bytes) = super::super::tiles::whole(&packet.textures[0]);
            (w as usize, h as usize, bytes)
        };
        let ramp = json!([[0, 1, 1, 1], [1, 0, 0, 0]]);
        for gradient in [
            json!({"color": ramp}),
            json!({"color": ramp, "rotation": 35, "offset": [0.1, -0.2]}),
            json!({"color": [[0, 1, 0, 0], [0.3, 0, 1, 0], [1, 0, 0, 1]], "transparency": [[0, 0], [1, 0]]}),
            json!({"color": ramp, "type": "Radial"}),
            json!({"color": ramp, "type": "Conical", "rotation": 20}),
            json!({"color": ramp, "type": "Elliptical", "rotation": 20}),
            json!({"color": ramp, "scale": 0.5, "tile": "Repeat"}),
            json!({"color": ramp, "scale": 0.4, "tile": "Mirror"}),
        ] {
            for (what, node) in [
                ("rounded frame", json!({"bg": {"color": [1, 1, 1]}, "corner": 12, "gradient": gradient})),
                ("border alone", json!({"bg": {"color": [0, 0, 0]}, "border": {"size": 40, "color": [1, 1, 1], "mode": "Inset"}, "gradient": gradient})),
                ("stroke", json!({"strokes": [{"mode": "Border", "joins": "Miter", "thickness": 10, "color": [1, 1, 1], "gradient": gradient}]})),
                ("rounded stroke", json!({"corner": 12, "strokes": [{"mode": "Border", "thickness": 10, "color": [1, 1, 1], "gradient": gradient}]})),
            ] {
                let (w, h, flat) = layer(node.clone(), None);
                let (tw, th, turned) = layer(node, Some(&quarter));
                assert_eq!((tw, th), (h, w), "{what}");
                let mut compared = 0;
                for j in 0..h {
                    for i in 0..w {
                        let (a, b) = (&flat[(j * w + i) * 4..][..4], &turned[(i * h + h - 1 - j) * 4..][..4]);
                        if a[3] == 255 && b[3] == 255 {
                            compared += 1;
                            assert!((0..3).all(|c| a[c].abs_diff(b[c]) <= 1), "{what}, {gradient}, pixel {i}, {j}: {a:?} unturned, {b:?} turned");
                        }
                    }
                }
                assert!(compared > 3000, "{what}: {compared} pixels compared");
            }
        }
        // and halfway from white to black that is 180
        let (w, h, bytes) = layer(json!({"bg": {"color": [1, 1, 1]}, "corner": 12, "gradient": {"color": ramp}}), Some(&quarter));
        let middle = bytes[(h / 2 * w + w / 2) * 4];
        assert!((178..=182).contains(&middle), "{middle}");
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
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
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
                let (width, height, bytes) = super::super::tiles::whole(&packet.textures[0]);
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
            DrawPreparer::new().prepare(&scene, &test_assets())
        };
        let large = scene([400, 200], 6000.)?;
        let sizes: Vec<_> = large.textures.iter().map(|t| (t.levels[0].width, t.levels[0].height)).collect();
        assert!(sizes.contains(&(400, 200)) && uploads_fit_a_texture(&large), "{sizes:?}");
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
    /// The exact boxes go to the shadows in the order they are drawn in, and none to one that its frame cuts, which is drawn
    /// after its equals: of a cut shadow and a normal one over another frame's, the cut one is the third
    #[test]
    fn exact_shadow_boxes_follow_the_drawing_order() {
        let exact = |below: usize, own: Value| {
            let shadow = json!({"color":[0,0,0],"blur":4,"spread":[0,0],"offset":[0,0]});
            let mut scene = SceneStore::default();
            scene.apply(&json!({"viewport":{"width":100,"height":100,"scale":1},"nodes":[{"id":1,"rect":[20,20,40,40],"shadows":vec![shadow; below]},{"id":2,"rect":[30,30,40,40],"shadows":own}],"layers":[{"draw":[1,2]}],"fonts":[],"images":[]})).unwrap();
            let mut boxes: Vec<_> = exact_shadow_boxes(&scene, 1.).into_keys().collect();
            boxes.sort_unstable();
            boxes
        };
        let (cut, normal) = (json!({"color":[0,0,0],"blur":4,"behind":false}), json!({"color":[0,0,0],"blur":4}));
        assert_eq!(exact(1, json!([cut, normal])), []);
        assert_eq!(exact(1, json!([normal, normal])), [(2, 1)]);
        assert_eq!(exact(2, json!([cut, normal])), [(2, 1)]);
        // (a cut one drawn first, by its ZIndex, lies under the normal one)
        let mut first = cut.clone();
        first["zIndex"] = json!(-1);
        assert_eq!(exact(1, json!([normal, first])), [(2, 0)]);
    }
    /// The layers of the image cache are counted by kind, whatever variant their key names
    #[test]
    fn layers_are_counted_under_their_kind() {
        let slots = |keys: &[&str]| keys.iter().map(|key| raster_slot(Some(key))).collect::<Vec<_>>();
        assert_eq!(slots(&["stroke:1", "stroke-local:1"]), [1, 1]);
        assert_eq!(slots(&["fill:1", "fill-local:1", "fill-straight:1", "fill-straight-local:1"]), [2; 4]);
        assert_eq!(slots(&["shadow:1", "straight-shadow:1", "cut-shadow:1"]), [3; 3]);
        assert_eq!(slots(&["texture:1", "gradborder-local:1"]), [4; 2]);
        assert_eq!(raster_slot(None), 5);
    }
    /// The layer of a long thin turned shadow holds what shows of it, not its whole box on the screen, which is far larger
    #[test]
    fn a_long_turned_shadows_layer_is_no_larger_than_the_target() {
        let layer_of = |length: f64, shadow: Value| {
            let c = std::f64::consts::FRAC_1_SQRT_2;
            let mut node = json!({"id":1,"rect":[100. - length / 2.,296,length,8],"matrix":[c,c,-c,c,100. - 100. * c + 300. * c,300. - 100. * c - 300. * c]});
            node["shadows"] = json!([shadow]);
            let mut scene = SceneStore::default();
            scene.apply(&json!({"viewport":{"width":400,"height":600,"scale":1},"nodes":[node],"layers":[{"draw":[1]}],"fonts":[],"images":[]})).unwrap();
            let packet = DrawPreparer::new().prepare(&scene, &AssetStore::new(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap(), true)).unwrap();
            let (width, height, bytes) = super::super::tiles::whole(packet.textures.last().expect("the shadow is drawn"));
            assert!(width <= 400 && height <= 600, "{width}x{height} for a length of {length}: {shadow}");
            // Its middle, on the frame's own at (100, 300)
            let [left, top, ..] = packet.texels[packet.passes[0].batches[0].record_offsets[0] as usize].map(|v| v as u32);
            bytes[(((300 - top) * width + 100 - left) * 4 + 3) as usize]
        };
        // (past what the shader's numbers hold, and longer still)
        let shadow = |inset: bool, behind: bool, blur: f64| json!({"behind":behind,"blur":blur,"color":[1,1,1],"inset":inset,"mode":"Shape","offset":[0,0],"spread":[0,0],"transparency":0});
        assert_eq!([90000., 200000.].map(|length| layer_of(length, shadow(false, true, 0.))), [255, 255]);
        // (past the texture limit, and within it)
        let layer = |shadow: Value| {
            let drawn = [60000., 4000.].map(|length| layer_of(length, shadow.clone()));
            assert_eq!(drawn[0], drawn[1], "{shadow}");
            drawn[0]
        };
        // (the frame leaves nothing of the one it cuts, the hole nothing of the Inset one; without a hole that one is whole)
        assert_eq!(layer(shadow(false, false, 0.)), 0);
        assert_eq!(layer(shadow(true, true, 0.)), 0);
        assert_eq!(layer(shadow(false, false, 6.)), 0);
        let mut closed = shadow(true, true, 0.);
        closed["spread"] = json!([20, 20]);
        assert_eq!(layer(closed), 255);
    }
    /// A turned shadow without blur that its frame doesn't cut makes no texture, however it turns, moves or grows
    #[test]
    fn a_turned_shadow_without_blur_makes_no_layer() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let assets = AssetStore::new(root, true);
        let mut preparer = DrawPreparer::new();
        let mut scene = SceneStore::default();
        scene.apply(&json!({"viewport":{"width":600,"height":400,"scale":1},"nodes":[],"layers":[{"draw":[1]}],"fonts":[],"images":[]})).unwrap();
        for (x, turn, w, corner) in [(100.375, 20., 120.5, 10), (105.375, 20., 120.5, 10), (105.375, 21., 120.5, 10), (105.375, 180., 120.5, 0), (105.375, 21., 130., 60)] {
            let (sin, cos) = f64::to_radians(turn).sin_cos();
            let (cx, cy) = (x + w / 2., 150.625);
            let shadow = json!({"behind":true,"blur":0,"color":[1,1,1],"inset":false,"mode":"Shape","offset":[0,0],"spread":[8,8],"transparency":0});
            let node = json!({"id":1,"rect":[x,120.625,w,60],"corner":corner,"matrix":[cos,sin,-sin,cos,cx - cos * cx + sin * cy,cy - sin * cx - cos * cy],"shadows":[shadow]});
            scene.apply(&json!({"delta":{"nodes":[node]}})).unwrap();
            let packet = preparer.prepare(&scene, &assets).unwrap();
            let records: Vec<u32> = packet.passes.iter().flat_map(|pass| &pass.batches).flat_map(|batch| batch.record_offsets.iter().copied()).collect();
            assert_eq!((packet.textures.len(), records.len()), (0, 1), "at {x}, turned {turn}");
        }
    }
    /// A stroke's layer holds the pixels past its box that its soft edge can reach, which grow with the scale
    #[test]
    fn a_strokes_layer_holds_its_margin() {
        let assets = AssetStore::new(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap(), true);
        for (scale, pad) in [(1., 2.), (8., 2.), (24., 4.), (64., 8.)] {
            for matrix in [Value::Null, json!([0, 1, -1, 0, 14, 0])] {
                let mut scene = SceneStore::default();
                let node = json!({"id":1,"rect":[4,4,6,6],"matrix":matrix,"corner":1,"strokes":[{"thickness":2,"color":[1,1,1],"position":"Outer","joins":"Round"}]});
                scene.apply(&json!({"viewport":{"width":14,"height":14,"scale":scale},"nodes":[node],"layers":[{"draw":[1]}],"fonts":[],"images":[]})).unwrap();
                let packet = DrawPreparer::new().prepare(&scene, &assets).unwrap();
                let records: Vec<_> = packet.passes.iter().flat_map(|pass| &pass.batches).flat_map(|batch| &batch.record_offsets).collect();
                let [at] = records[..] else { panic!("{} records at {scale}x", records.len()) };
                let bounds = packet.texels[*at as usize].map(f64::from);
                assert_eq!(bounds, [2. * scale - pad, 2. * scale - pad, 12. * scale + pad, 12. * scale + pad], "at {scale}x, {matrix}");
                assert!(pad > super::super::edges::stroke_margin(scale) + 0.5);
            }
        }
    }
    /// stroke_strip_pixels against the whole field shaded where there is coverage, then premultiplied (the path it
    /// replaces): round and square corners, Inner, Center and Outer, a fading gradient
    #[test]
    fn a_gradient_stroke_from_its_four_rows_is_the_whole_fields() {
        for (radii, thickness, position, rotation) in [
            ([12.; 4], 3., "Outer", 0),
            ([0.; 4], 2.5, "Inner", 0),
            ([20., 0., 6., 30.], 4., "Center", 0),
            ([12.; 4], 3., "Outer", 90),
            ([20., 0., 6., 30.], 4., "Center", 270),
        ] {
            let g = json!({"color":[[0,1,0,0],[0.4,0.3,0.9,0.2],[1,0,0,1]],"transparency":[[0,0],[1,0.5]],"rotation":rotation});
            let (x, y, w, h) = (10., 22., 260u32, 90u32);
            let rect = Rect::new(x + 6.3, y + 6.6, 247.2, 77.5);
            let coverage = super::super::coverage::border_stroke_alpha(
                rect, radii, 38., thickness, super::super::coverage::stroke_reach(position, thickness), "Round", [x as i32, y as i32], [w, h], invert(IDENTITY), 1.5,
            );
            assert!(coverage.iter().any(|c| *c > 0.) && coverage.iter().any(|c| *c <= 0.));
            let mesh = super::super::gradients::gradient_mesh(&g, [rect.x, rect.y, rect.w, rect.h], [240., 220., 255.], 200., [0.; 4]);
            let bounds = [x, y, x + w as f64, y + h as f64];
            let rows = mesh.field_by_rows(bounds).expect("a horizontal or vertical gradient repeats its parts");
            let field = mesh.field_where(bounds, |k| coverage[k] > 0.);
            let mut whole = vec![0; coverage.len() * 4];
            for (k, p) in whole.chunks_exact_mut(4).enumerate() {
                if coverage[k] <= 0. {
                    continue;
                }
                p[3] = super::super::coverage::stroke_alpha_byte(coverage[k] as f64, field[k * 4 + 3] as f64);
                for c in 0..3 {
                    p[c] = gpu8(field[k * 4 + c] as f64 / 255.);
                }
            }
            premultiply(&mut whole);
            assert!(stroke_strip_pixels(&coverage, &rows, w as usize) == whole, "{radii:?} {thickness} {position} {rotation}");
        }
    }
    /// gradient_fill_bands against the whole field and coverage (the shading it replaces), byte for byte: sizes,
    /// crops, mixed and pill radii, unsnapped sizes, opaque and fading gradients
    #[test]
    fn a_horizontal_gradient_fill_from_its_bands_is_the_whole_fields() {
        let gradients = [
            json!({"color":[[0,1,0,0],[0.37,0.2,0.9,0.1],[1,0,0,1]],"transparency":[[0,0],[1,0.6]]}),
            json!({"color":[[0,0.1,0.2,0.3],[1,0.9,0.8,0.7]],"offset":[0.2,0]}),
            json!({"color":[[0,0.1,0.2,0.3],[1,0.9,0.8,0.7]],"rotation":180}),
            json!({"color":[[0,1,0,0],[0.37,0.2,0.9,0.1],[1,0,0,1]],"transparency":[[0,0],[1,0.6]],"rotation":90}),
            json!({"color":[[0,0.1,0.2,0.3],[0.5,1,1,1],[1,0.9,0.8,0.7]],"rotation":270,"offset":[0,0.3]}),
            json!({"color":[[0,0.1,0.2,0.3],[1,0.9,0.8,0.7]],"rotation":90,"tile":"Mirror"}),
            json!({"color":[[0,1,1,1],[0.5,0,0,0],[1,1,1,1]],"transparency":[[0,0.3],[0.5,0],[1,1]],"tile":"Mirror","scale":0.5}),
        ];
        // (rect origin, rect size, unsnapped size, radii, crop origin and size within the rect)
        type Case = ([i32; 2], [u32; 2], [f64; 2], [f64; 4], [i32; 2], [u32; 2]);
        let cases: [Case; 8] = [
            ([10, 20], [160, 47], [160.4, 46.7], [8.; 4], [0, 0], [160, 47]),
            ([11, 21], [160, 47], [159.6, 47.2], [12., 0., 5., 30.], [0, 0], [160, 47]),
            ([3, 8], [40, 20], [40., 20.], [10.; 4], [0, 0], [40, 20]),
            ([4, 7], [120, 90], [120.3, 90.1], [6.5; 4], [7, 13], [60, 40]),
            ([5, 6], [120, 90], [120., 90.], [6.; 4], [0, 50], [120, 40]),
            ([0, 1], [33, 9], [33.2, 9.4], [2.; 4], [0, 0], [33, 9]),
            ([9, 2], [64, 64], [64., 64.], [0.; 4], [0, 3], [64, 30]),
            ([2, 3], [200, 31], [200.8, 30.6], [15.4, 15.4, 0., 0.], [17, 0], [150, 31]),
        ];
        let mut taken = 0;
        for g in &gradients {
            for (origin, size, unsnapped, radii, at, extent) in cases {
                let raw = [origin[0] as f64 - 0.2, origin[1] as f64 + 0.1, unsnapped[0], unsnapped[1]];
                let mesh = super::super::gradients::gradient_mesh(g, raw, [255., 200., 100.], 230., [0.; 4]);
                let bounds = [
                    (origin[0] + at[0]) as f64,
                    (origin[1] + at[1]) as f64,
                    (origin[0] + at[0] + extent[0] as i32) as f64,
                    (origin[1] + at[1] + extent[1] as i32) as f64,
                ];
                // (a turned gradient whose slope is not exactly horizontal is shaded per pixel: not this path)
                let Some(rows) = mesh.field_by_rows(bounds) else {
                    assert!(g.get("rotation").is_some_and(|r| r != 90) || g.get("tile").is_some(), "{g}: rows or periods");
                    continue;
                };
                taken += 1;
                let limit = (raw[2].min(raw[3]) / 2.0).max(0.0);
                let screen = [origin[0] as i64, origin[1] as i64];
                let banded = gradient_fill_bands(&rows, size, radii, limit, at, extent, screen);
                let field = mesh.field(bounds);
                let coverage = if radii.iter().any(|v| *v > 0.) {
                    super::super::coverage::corner_coverage_region_on_screen(
                        size[0], size[1], radii, limit, at[0], at[1], extent[0], extent[1], super::super::coverage::corner_blocks_enabled().then_some(screen),
                    )
                } else {
                    vec![1.; (extent[0] * extent[1]) as usize]
                };
                let whole: Vec<u8> = (0..coverage.len())
                    .flat_map(|k| {
                        let f = &field[k * 4..k * 4 + 4];
                        [
                            gpu8(f[0] as f64 / 255.),
                            gpu8(f[1] as f64 / 255.),
                            gpu8(f[2] as f64 / 255.),
                            gpu8(f[3] as f64 / 255. * coverage[k]),
                        ]
                    })
                    .collect();
                assert!(whole.chunks_exact(4).any(|p| p != &whole[..4]), "the case shades something");
                assert_eq!(banded, whole, "{g} {origin:?} {size:?} {radii:?} {at:?} {extent:?}");
            }
        }
        assert!(taken >= 32, "{taken} cases took the banded path");
    }
    #[test]
    fn square_gradient_does_not_apply_a_corner_mask() {
        let mut scene = SceneStore::default();
        scene.apply(&json!({"viewport":{"width":8,"height":8,"scale":1},"nodes":[{"id":1,"rect":[0,0,5,5],"bg":{"color":[1,1,1]},"gradient":{"color":[[0,1,0,0],[1,0,1,0]]}}],"layers":[{"draw":[1]}],"fonts":[],"images":[]})).unwrap();
        let assets = test_assets();
        let packet = DrawPreparer::new().prepare(&scene, &assets).unwrap();
        let pixels = &packet.textures[0].levels[0].bytes;
        assert_eq!(pixels.len(), 100);
        assert!(pixels.chunks_exact(4).all(|p| p[3] == 255));
    }
    #[test]
    fn retained_nodes_reuse_records_and_reset_never_aliases_textures() {
        let mut scene = SceneStore::default();
        scene.apply(&json!({"viewport":{"width":32,"height":24,"scale":1},"background":[0,0,0],"nodes":[{"id":1,"rect":[2,3,15,12],"bg":{"color":[1,0.5,0.25]},"corner":4}],"layers":[{"draw":[1]}],"fonts":[],"images":[]})).unwrap();
        let assets = test_assets();
        let mut draw = DrawPreparer::new();
        let first = draw.prepare(&scene, &assets).unwrap();
        let cold = draw.last_stats().clone();
        // The same scene again draws nothing new
        let same = draw.prepare(&scene, &assets).unwrap();
        assert!(same.unchanged && same.texels.is_empty() && same.textures.is_empty());
        // A scene holding the same node 1 (and one more, not drawn) reuses its records
        scene
            .apply(&json!({"delta":{"nodes":[{"id":2,"rect":[0,0,1,1]}]}}))
            .unwrap();
        let second = draw.prepare(&scene, &assets).unwrap();
        let warm = draw.last_stats();
        assert!(!second.unchanged);
        assert_eq!(cold.node_cache_misses, 1);
        assert_eq!(cold.backgrounds, 1);
        assert_eq!(warm.node_cache_hits, 1);
        assert_eq!(warm.nodes_prepared, 0);
        assert_eq!(warm.backgrounds, 0);
        assert_eq!(warm.pixel_bytes_processed, 0);
        assert_eq!(warm.record_texels, second.texels.len());
        assert_eq!(cold.texture_upload_bytes, 15 * 12 * 4);
        assert!(warm.total_ms >= warm.category_ms());
        assert!(!first.textures.is_empty());
        assert!(second.textures.is_empty());
        assert_eq!(first.texels, second.texels);
        assert_eq!(
            first.passes[0].batches[0].record_offsets,
            second.passes[0].batches[0].record_offsets
        );
        let old = first.textures[0].id;
        draw.reset_resources();
        let third = draw.prepare(&scene, &assets).unwrap();
        assert!(third.retire_textures.contains(&old));
        assert_ne!(third.textures[0].id, old);
    }
    #[test]
    fn culled_leaf_preserves_separate_visible_child_and_layer_order() {
        let mut scene = SceneStore::default();
        scene.apply(&json!({"viewport":{"width":32,"height":24,"scale":1},"nodes":[{"id":1,"rect":[0,0,10,10],"culled":true,"bg":{"color":[1,0,0]}},{"id":2,"rect":[4,5,6,7],"bg":{"color":[0,1,0]}}],"layers":[{"displayOrder":1,"draw":[1]},{"displayOrder":0,"draw":[2]}],"fonts":[],"images":[]})).unwrap();
        let assets = test_assets();
        let packet = DrawPreparer::new().prepare(&scene, &assets).unwrap();
        assert_eq!(
            packet.passes[0]
                .batches
                .iter()
                .map(|b| b.record_offsets.len())
                .sum::<usize>(),
            1
        );
        assert_eq!(packet.texels[64], [4., 5., 10., 12.]);
    }
    /// An unturned object whose rect touches its clip draws nothing of its own, also not the border that reaches in; its child is
    /// drawn, on the screen and in a CanvasGroup, and a group is left out in the same way (data/studio/outside-clip.json)
    #[test]
    fn an_object_outside_its_clip_draws_only_its_children() {
        let records = |y: i32, grouped: bool, more: Value, child: bool| {
            let mut node = json!({"id":1,"rect":[4,y,10,10],"clip":[0,0,32,24],"bg":{"color":[1,0,0]},"border":{"size":4,"color":[1,1,1]}});
            node.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let mut draw = vec![if node["group"].is_object() { json!({"group":1,"draw":[1]}) } else { json!(1) }];
            draw.extend(child.then(|| json!(2)));
            if grouped {
                draw.insert(0, json!(3));
                draw = vec![json!({"group":3,"draw":draw})];
            }
            let mut scene = SceneStore::default();
            scene.apply(&json!({"viewport":{"width":32,"height":24,"scale":1},"nodes":[{"id":3,"rect":[0,0,32,24],"group":{"transparency":0,"color":[1,1,1]}},node,{"id":2,"rect":[4,5,6,7],"clip":[0,0,32,24],"bg":{"color":[0,1,0]}}],"layers":[{"draw":draw}],"fonts":[],"images":[]})).unwrap();
            let assets = AssetStore::new(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap(), true);
            let packet = DrawPreparer::new().prepare(&scene, &assets).unwrap();
            packet.passes.iter().flat_map(|pass| &pass.batches).map(|batch| batch.record_offsets.len()).sum::<usize>()
        };
        for grouped in [false, true] {
            let alone = records(-100, grouped, json!({}), true);
            assert!(alone > records(-100, grouped, json!({}), false), "the child, in a group: {grouped}");
            for own in [json!({}), json!({"group":{"transparency":0,"color":[1,1,1]}})] {
                assert_eq!(records(-10, grouped, own.clone(), true), alone, "{own} touching, in a group: {grouped}");
                assert!(records(-9, grouped, own.clone(), true) > alone, "{own} a pixel inside, in a group: {grouped}");
            }
            assert!(records(-10, grouped, json!({"culled":false}), true) > alone, "in a turn taken back, in a group: {grouped}");
        }
    }
    /// An object that stays outside its clip or off the screen isn't read again every frame, and draws once it is back inside
    #[test]
    fn what_draws_nothing_is_kept_like_the_rest() {
        let assets = AssetStore::new(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap(), true);
        let mut scene = SceneStore::default();
        scene.apply(&json!({"viewport":{"width":40,"height":24,"scale":1},"nodes":[{"id":1,"rect":[2,14,6,6],"clip":[0,0,40,12],"bg":{"color":[1,0,0]}},{"id":2,"rect":[2,4,6,6],"bg":{"color":[1,0,0]}},{"id":3,"rect":[50,4,6,6],"bg":{"color":[0,1,0]}}],"layers":[{"draw":[1,2,3]}],"fonts":[],"images":[]})).unwrap();
        let mut draw = DrawPreparer::new();
        draw.prepare(&scene, &assets).unwrap();
        for x in 3..5 {
            scene.apply(&json!({"delta":{"nodes":[{"id":2,"rect":[x,4,6,6],"bg":{"color":[1,0,0]}}]}})).unwrap();
            draw.prepare(&scene, &assets).unwrap();
            assert_eq!(draw.last_stats().retained_walk_hits, 2);
        }
        // back in its clip it draws again
        scene.apply(&json!({"delta":{"nodes":[{"id":1,"rect":[2,4,6,6],"clip":[0,0,40,12],"bg":{"color":[1,0,0]}}]}})).unwrap();
        let count = |packet: &RenderPacket| packet.passes.iter().flat_map(|pass| &pass.batches).map(|batch| batch.record_offsets.len()).sum::<usize>();
        assert_eq!(count(&draw.prepare(&scene, &assets).unwrap()), 2);
    }
    /// An object that a narrower screen leaves outside is not drawn from the last frame's records, also in a CanvasGroup, whose
    /// texture is as large as before (data/studio/screen-edge.json)
    #[test]
    fn a_narrower_screen_leaves_out_what_lies_off_it() {
        for draw in [json!([1, 2]), json!([{"group":3,"draw":[3,1,2]}])] {
            let mut scene = SceneStore::default();
            scene.apply(&json!({"viewport":{"width":40,"height":24,"scale":1},"nodes":[{"id":3,"rect":[0,0,60,24],"group":{"transparency":0,"color":[1,1,1]}},{"id":1,"rect":[2,4,6,6],"bg":{"color":[0,1,0]}},{"id":2,"rect":[40,4,10,10],"bg":{"color":[1,0,0]},"border":{"size":6,"color":[1,1,1]}}],"layers":[{"draw":draw}],"fonts":[],"images":[]})).unwrap();
            let assets = AssetStore::new(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap(), true);
            let count = |packet: &RenderPacket| packet.passes.iter().flat_map(|pass| &pass.batches).map(|batch| batch.record_offsets.len()).sum::<usize>();
            let mut kept = DrawPreparer::new();
            let touching = count(&kept.prepare(&scene, &assets).unwrap());
            // (the picture's size in device pixels stays 40 x 24, so that alone redraws nothing)
            let mut resize = |width: f64| {
                scene.apply(&json!({"delta":{"header":{"viewport":{"width":width,"height":24,"scale":1}}}})).unwrap();
                let records = count(&kept.prepare(&scene, &assets).unwrap());
                assert_eq!(records, count(&DrawPreparer::new().prepare(&scene, &assets).unwrap()), "{draw} at {width}");
                records
            };
            let off = resize(39.75);
            assert!(off < touching, "{draw}: {off} of {touching} records");
            assert_eq!(resize(40.), touching, "{draw}: wide again");
        }
    }
    /// The screen's edge leaves out nothing in a world GUI's layer, whose canvas ends elsewhere: a turned object and a group whose
    /// drawn bounds end 4 px off the left edge draw the border that reaches 4 px in, on the canvas, in a CanvasGroup and as a
    /// CanvasGroup; on the screen they draw nothing. Nor does it in a picture cut out of a larger screen.
    #[test]
    fn only_the_screens_own_edge_leaves_objects_out() {
        let assets = AssetStore::new(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap(), true);
        let prepared = |layer: Value, viewport: Value, node: Value| {
            let mut scene = SceneStore::default();
            scene.apply(&json!({"viewport":viewport,"nodes":[{"id":3,"rect":[0,0,100,40],"group":{"transparency":0,"color":[1,1,1]}},node],"layers":[layer],"fonts":[],"images":[]})).unwrap();
            let shadows = exact_shadow_boxes(&scene, 1.).len();
            let packet = DrawPreparer::new().prepare(&scene, &assets).unwrap();
            (packet.passes.iter().flat_map(|pass| &pass.batches).map(|batch| batch.record_offsets.len()).sum::<usize>(), shadows)
        };
        let canvas = json!({"width":100,"height":40,"scale":1});
        // a quarter turn about its center, (-9, 15)
        let turned = json!({"id":1,"rect":[-19,10,20,10],"matrix":[0,1,-1,0,6,24],"bg":{"color":[1,0,0]},"border":{"size":8,"color":[1,1,1]}});
        let mut group = turned.clone();
        group["group"] = json!({"transparency":0,"color":[1,1,1]});
        let shadow = json!({"color":[1,1,1],"transparency":0,"spread":[16,16],"offset":[0,0],"blur":0});
        let shaded = json!({"id":1,"rect":[-24,10,20,10],"shadows":[shadow,shadow,shadow]});
        let gone = json!({"id":2,"rect":[0,0,1,1]});
        for (draw, node) in [(json!([1]), &turned), (json!([{"group":3,"draw":[3,1]}]), &turned), (json!([{"group":1,"draw":[1]}]), &group), (json!([{"group":3,"draw":[3,{"group":1,"draw":[1]}]}]), &group)] {
            let without = prepared(json!({"draw":draw}), canvas.clone(), gone.clone()).0;
            assert_eq!(prepared(json!({"draw":draw}), canvas.clone(), node.clone()).0, without, "{draw} off the screen");
            assert!(prepared(json!({"draw":draw,"world":"BillboardGui"}), canvas.clone(), node.clone()).0 > without, "{draw} past a canvas");
        }
        assert_eq!(prepared(json!({"draw":[1]}), canvas.clone(), shaded.clone()).1, 0, "shadows off the screen");
        assert!(prepared(json!({"draw":[1],"world":"BillboardGui"}), canvas.clone(), shaded).1 > 0, "shadows past a canvas");
        // 5 px of a border of 6 px, of an object 1 px right of the picture
        let right = json!({"id":1,"rect":[101,10,10,10],"bg":{"color":[1,0,0]},"border":{"size":6,"color":[1,1,1]}});
        assert_eq!(prepared(json!({"draw":[1]}), canvas, right.clone()).0, 0, "off the screen");
        assert!(prepared(json!({"draw":[1]}), json!({"width":100,"height":40,"scale":1,"screen":[200,80]}), right).0 > 0, "on a larger screen");
    }
}

/// Whether a ViewportFrame's fill is drawn as part of its image: Studio draws the frame's world into a target
/// cleared to its background and draws that target as the frame's image, so ImageColor3, ImageTransparency,
/// a UIGradient, a UICorner and Rotation apply to the fill and the picture as one layer, the picture replacing
/// the fill where it covers it; the border is drawn apart, untinted and unfaded (Studio 0.747,
/// fixtures/viewport-probe-fade.luau and viewport-probe-layer.luau). The 3D worker draws the picture over
/// the snapshot's `background` (viewports.rs); without a picture the fill is drawn as a Frame's.
/// Whether a node's records keep its image's stamp (node_records::image_stamps_enabled)
fn stamps_enabled_for(node: &Value) -> bool {
    node["image"].is_object() && super::node_records::image_stamps_enabled()
}
pub(crate) fn viewport_layer(node: &Value, assets: &crate::assets::AssetStore) -> bool {
    node["viewport"]["background"].is_object()
        && node["image"]["uri"]
            .as_str()
            .is_some_and(|uri| uri.starts_with("r-interface-viewport://") && assets.image(uri).is_some())
}

pub(crate) struct BuildContext {
    pub origin: [f64; 2],
    pub width: u32,
    pub height: u32,
    pub target: TextureId,
    pub batches: Vec<DrawBatch>,
    pub clear: Option<[u8; 4]>,
}
impl BuildContext {
    pub fn new(target: TextureId, width: u32, height: u32, origin: [f64; 2]) -> Self {
        Self {
            origin,
            width,
            height,
            target,
            batches: Vec::new(),
            clear: Some([0; 4]),
        }
    }
}
struct CachedTexture {
    id: TextureId,
    bytes: usize,
    last: u64,
    width: u32,
    height: u32,
    class: TextureClass,
    /// The revision last uploaded (a tiled layer uploaded whole again takes the next)
    revision: u64,
    /// The layer's bytes (shared with the image cache's layer and the upload), compared on a hash hit
    data: std::sync::Arc<[u8]>,
}
pub struct DrawPreparer {
    pub(crate) stats: DrawStats,
    pub(crate) packet: RenderPacket,
    pub(crate) scale: f64,
    /// The scale the scene's text is laid out and rasterized at (scene.rs Viewport::glyph_scale): its text layers are
    /// drawn magnified by scale / text_scale
    pub(crate) text_scale: f64,
    next_id: u64,
    pub(crate) frame: u64,
    textures: FxHashMap<u64, Vec<CachedTexture>>,
    texture_keys: FxHashMap<TextureId, u64>,
    /// Resident textures uploaded tiled (tile_layers)
    tiled: FxHashMap<TextureId, Tiled>,
    node_cache: super::node_records::NodeRecordCache,
    pub(crate) retired: Vec<TextureId>,
    pub(crate) group_cache: super::groups::GroupCache,
    pub(crate) image_cache: super::images::ImageCache,
    pub(crate) gpu_image_cache: super::image_records::GpuImageCache,
    /// An image's texture holds the mip levels its quads sample and those below, not the whole chain ([`Self::drawing_once`])
    pub(crate) drawn_levels_only: bool,
    /// The textures of images left out of a frame, each said once (image_left_out)
    pub(crate) images_left_out: std::collections::HashSet<String>,
    /// Layers whose pixels are rasterized at the end of prepare, all in parallel (texture ids are
    /// assigned when they are queued, so records reference them like any upload)
    pending: Vec<PendingRaster>,
    /// Those started on the raster pool while the frame's nodes are still drawn (queue_raster)
    rasters_ahead: Option<super::raster_ahead::RasterAhead<Rastered>>,
    /// Image cache keys queued this frame: a second request shares the first one's texture
    pending_keys: FxHashMap<String, TextureId>,
    /// Text composites queued this frame by quads hash (indices into `pending`)
    pending_text: FxHashMap<u64, Vec<usize>>,
    /// Image cache layers already uploaded, by their shared pixel allocation (the Arc is kept so
    /// the address cannot be reused): a cache hit finds its texture without hashing its bytes
    layer_textures: FxHashMap<usize, (std::sync::Arc<[u8]>, TextureId)>,
    /// This frame's exactly blended shadow parts: (node id, shadow index) -> device box (exact_shadow_boxes)
    exact_shadows: HashMap<(u64, usize), [f64; 4]>,
    /// Composited text layers by their quads (text::TextLayerCache)
    text_cache: super::text::TextLayerCache,
    /// The asset revision (AssetStore::render_revision) of the last frame
    render_revision: Option<u64>,
    /// A text drawn since this was reset could not be laid out (draw_owned: its records hold only under these assets)
    text_errored: bool,
    /// A text drawn since this was reset drew a glyph from a fallback key, or by a path that does not say
    /// (draw_owned: its records hold only under these text inputs)
    text_fallback: bool,
    /// The scene of the last packet prepared (its nodes, layers, header and fonts are shared, never
    /// copied) and the asset revision it saw: an identical next scene draws nothing new
    last_scene: Option<(SceneStore, u64)>,
    /// The retained display list: every node record drawn this frame, in draw order, and last frame's.
    /// A node drawn again in the same place of the order with the same context reuses its records
    /// without a cache lookup (drawn_list_hit); the node record cache serves the rest.
    drawn: Vec<DrawnNode>,
    drawn_before: Vec<DrawnNode>,
    drawn_cursor: usize,
    /// Node ids whose node differs from the last prepared scene's (added, removed or replaced), and
    /// whether the walk may take unchanged nodes' records by id
    changed_nodes: rustc_hash::FxHashSet<u64>,
    walk_retained: bool,
    /// The width and height of the screen whose edge leaves out what lies off it (geometry.rs left_out); None in a world GUI's
    /// layer
    pub(crate) screen: Option<[f64; 2]>,
    /// Record texels of the last packet (the next one is allocated at that size)
    texel_capacity: usize,
    /// emit drops records that draw nothing (off by record-format tests only)
    pub(crate) cull_records: bool,
    /// Bytes of the resident layer textures (`textures`)
    texture_bytes: usize,
    /// No texture was retired since last frame's packet
    textures_stable: bool,
    /// Nodes with shadows, kept up to date from changed_nodes; exact_shadow_boxes is recomputed only when
    /// one of them, the draw order or the scale changes
    shadowed: rustc_hash::FxHashSet<u64>,
    shadowed_known: bool,
    shadows_layers: usize,
    /// Stroke coverage by the stroke's geometry, without its colour and transparency: a
    /// stroke whose transparency or colour changes (a hover tween) is tinted from it (tint_stroke), not
    /// rasterized again. Least recently used entries leave past STROKE_COVERAGE_BUDGET bytes.
    stroke_coverage: FxHashMap<String, (std::sync::Arc<StrokeCoverage>, u64)>,
    stroke_coverage_bytes: usize,
    /// Coverage computed by this frame's queued stroke rasters, stored once they ran
    pending_coverage: Vec<(String, Queued<StrokeCoverage>)>,
    /// A shadow's alpha bytes by its geometry, without its colour: a shadow whose colour animates is
    /// tinted from them, not rasterized again (kept like stroke_coverage, within SHADOW_ALPHA_BUDGET)
    shadow_alpha: FxHashMap<String, (std::sync::Arc<Vec<u8>>, u64)>,
    shadow_alpha_bytes: usize,
    /// Alpha computed by this frame's queued shadow rasters, stored once they ran
    pending_shadow_alpha: Vec<(String, Queued<Vec<u8>>)>,
    /// The node draw_node_uncached is drawing (0: none), whose layer misses layer_misses tracks
    layer_node: u64,
    /// By node: the last frame one of its layers missed the image cache, and whether those misses go on
    /// probation (redrawn_layer)
    layer_misses: FxHashMap<u64, (u64, bool)>,
    /// How long a frame with a Sky backdrop (the header's `sky`, crate::backdrop) waits for its picture: a
    /// render waits; the storybook's preview (None) draws on and draws again once the picture comes
    backdrop_wait: Option<std::time::Duration>,
    /// The last frame's Sky backdrop: still being drawn, or why it could not be drawn
    pub backdrop_pending: bool,
    pub backdrop_error: Option<String>,
    /// crate::backdrop::revision() when the last frame looked its sky up
    backdrop_seen: u64,
    /// A text that cannot be drawn (its glyphs missing, none on the way) draws nothing instead of failing the frame
    /// ([`Self::skipping_failed_text`])
    skip_failed_text: bool,
}
/// How long a render's frame waits for its Sky backdrop (r-object starting, a place's sky textures downloading)
pub const BACKDROP_WAIT: std::time::Duration = std::time::Duration::from_secs(300);
/// A stroke's coverage (coverage::border_stroke_alpha) for its layer's pixels
pub(crate) struct StrokeCoverage {
    coverage: Vec<f32>,
}
impl StrokeCoverage {
    fn bytes(&self) -> usize {
        self.coverage.len() * 4 + 64
    }
}
const STROKE_COVERAGE_BUDGET: usize = 48 << 20;
const SHADOW_ALPHA_BUDGET: usize = 16 << 20;
/// A stroke layer's premultiplied pixels from its coverage, colour and vertex alpha byte (exactly the
/// stroke raster's: coverage::stroke_alpha_byte per pixel, then premultiply)
fn tint_stroke(coverage: &StrokeCoverage, rgb: [u8; 3], a: u8) -> Vec<u8> {
    // Premultiplied as it goes; a pixel without coverage (the stroke's hole) stays transparent black
    let mut bytes = vec![0; coverage.coverage.len() * 4];
    for k in covered(&coverage.coverage) {
        let p = &mut bytes[k * 4..k * 4 + 4];
        let alpha = super::coverage::stroke_alpha_byte(coverage.coverage[k] as f64, a as f64);
        for c in 0..3 {
            p[c] = super::geometry::mul_div255(rgb[c], alpha);
        }
        p[3] = alpha;
    }
    bytes
}
/// The pixels of a stroke's layer that have coverage, in order: 16 without any are passed over at once (the hole)
fn covered(coverage: &[f32]) -> impl Iterator<Item = usize> + '_ {
    let some = |run: &[f32]| run.iter().fold(false, |some, v| some | (*v > 0.));
    let runs = coverage.chunks(16).enumerate().filter(move |(_, run)| some(run));
    runs.flat_map(|(n, run)| (0..run.len()).filter(|i| run[*i] > 0.).map(move |i| n * 16 + i))
}
/// A node's records as drawn in a frame. `node` is the address of the scene's node: last_scene holds
/// that scene (and so the node) until these entries are replaced or cleared (reset_resources), so the
/// address identifies it.
struct DrawnNode {
    id: u64,
    node: usize,
    context: super::node_records::RecordContext,
    records: std::sync::Arc<super::node_records::RecordedNode>,
    /// Its records depend on the assets (node_records::asset_dependent): dropped when they change
    asset_dependent: bool,
}
thread_local! {
    /// The image cache's source for layers computed from geometry alone (one shared empty allocation)
    static NO_SOURCE: std::sync::Arc<[u8]> = std::sync::Arc::from(Vec::<u8>::new());
}
/// Layer-cache hits whose bytes differed from a fresh raster (R_INTERFACE_VERIFY_LAYER_CACHE=1)
pub static LAYER_CACHE_MISMATCHES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Layer-cache hits checked against a fresh raster (R_INTERFACE_VERIFY_LAYER_CACHE=1)
pub static LAYER_CACHE_VERIFIED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// R_INTERFACE_VERIFY_LAYER_CACHE=1: every cache hit is rasterized again where it is drawn now and compared with
/// the cached bytes (a layer keyed relative to its origin must equal the one rasterized elsewhere);
/// mismatches are counted and reported on stderr. A diagnostic: it costs a raster per hit.
fn verify_layer_hit(key: &str, cached: &[u8], raster: Box<dyn FnOnce() -> Vec<u8> + Send>) {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var("R_INTERFACE_VERIFY_LAYER_CACHE").as_deref() == Ok("1")) {
        return;
    }
    use std::sync::atomic::Ordering;
    LAYER_CACHE_VERIFIED.fetch_add(1, Ordering::Relaxed);
    let fresh = raster();
    if fresh[..] != cached[..] {
        let count = LAYER_CACHE_MISMATCHES.fetch_add(1, Ordering::Relaxed) + 1;
        if count <= 20 {
            let differing = fresh.iter().zip(cached).filter(|(a, b)| a != b).count();
            eprintln!(
                "r-interface: layer cache hit differs from a fresh raster ({differing} bytes): {}",
                key.chars().take(300).collect::<String>()
            );
        }
    }
}
pub(crate) struct PendingRaster {
    id: TextureId,
    width: u32,
    height: u32,
    class: TextureClass,
    work: RasterWork,
    /// Stored in the image cache once rasterized
    image: Option<CachedImage>,
    /// Stored in the text cache once rasterized
    text: Option<(super::text::TextStore, super::text::TextPixels)>,
}
type RasterJob = Box<dyn FnOnce() -> Vec<u8> + Send>;
enum RasterWork {
    /// Run with the frame's others once its nodes are drawn
    Queued(RasterJob),
    /// On the raster pool already: its index in DrawPreparer::rasters_ahead
    Started(usize),
}
/// The pixels of a frame's queued layers below which they are rasterized on the GUI thread
const SERIAL_RASTER_PIXELS: u64 = 32 * 1024;
/// A queued layer's pixels, their content key and the time its job took
struct Rastered {
    bytes: LevelBytes,
    key: u64,
    elapsed: std::time::Duration,
}
impl Default for DrawPreparer {
    fn default() -> Self {
        Self::new()
    }
}
impl DrawPreparer {
    pub fn new() -> Self {
        Self {
            stats: DrawStats::default(),
            packet: RenderPacket::default(),
            scale: 1.,
            text_scale: 1.,
            next_id: 1,
            frame: 0,
            textures: FxHashMap::default(),
            texture_keys: FxHashMap::default(),
            tiled: FxHashMap::default(),
            node_cache: Default::default(),
            retired: Vec::new(),
            group_cache: Default::default(),
            image_cache: Default::default(),
            gpu_image_cache: Default::default(),
            drawn_levels_only: false,
            images_left_out: Default::default(),
            pending: Vec::new(),
            rasters_ahead: None,
            pending_keys: FxHashMap::default(),
            pending_text: FxHashMap::default(),
            layer_textures: FxHashMap::default(),
            exact_shadows: HashMap::new(),
            text_cache: Default::default(),
            render_revision: None,
            text_errored: false,
            text_fallback: false,
            last_scene: None,
            drawn: Vec::new(),
            drawn_before: Vec::new(),
            drawn_cursor: 0,
            changed_nodes: Default::default(),
            walk_retained: false,
            screen: None,
            texel_capacity: 0,
            cull_records: true,
            texture_bytes: 0,
            textures_stable: false,
            shadowed: Default::default(),
            shadowed_known: false,
            shadows_layers: 0,
            stroke_coverage: Default::default(),
            stroke_coverage_bytes: 0,
            pending_coverage: Vec::new(),
            shadow_alpha: Default::default(),
            shadow_alpha_bytes: 0,
            pending_shadow_alpha: Vec::new(),
            layer_node: 0,
            layer_misses: Default::default(),
            backdrop_wait: Some(BACKDROP_WAIT),
            backdrop_pending: false,
            backdrop_error: None,
            backdrop_seen: 0,
            skip_failed_text: false,
        }
    }
    /// A preparer that draws a text whose glyphs are missing with none on the way as nothing for the frame, counting it
    /// (DrawStats::texts_failed), instead of failing the frame: play's, whose window would otherwise show its last
    /// frame until that text left the screen
    pub fn skipping_failed_text(mut self, skip: bool) -> Self {
        self.skip_failed_text = skip;
        self
    }
    fn text_failed(&mut self, error: &super::text::TextError) {
        self.stats.texts_failed += 1;
        if self.stats.text_error.is_none() {
            self.stats.text_error = Some(error.to_string());
        }
    }
    /// A preparer whose frames never wait for their Sky backdrop (the storybook's preview): one drawn before the sky is
    /// ready shows the clear colour, and the next prepare draws the sky once crate::backdrop has it
    pub fn without_backdrop_wait(mut self) -> Self {
        self.backdrop_wait = None;
        self
    }
    pub fn last_stats(&self) -> &DrawStats {
        &self.stats
    }
    /// What the preparer keeps between frames, in bytes (the render service's /memory)
    pub fn memory(&self) -> serde_json::Value {
        serde_json::json!({
            "uploadedLayerCopies": self.texture_bytes,
            "nodeRecords": self.node_cache.bytes(),
            "groups": self.group_cache.resident_bytes(),
            "imageCache": self.image_cache.bytes(),
            "imageCacheStats": self.image_cache.stats(),
            "gpuImageCache": self.gpu_image_cache.bytes(),
            "textCache": self.text_cache.bytes(),
            "strokeCoverage": self.stroke_coverage_bytes,
            "shadowAlpha": self.shadow_alpha_bytes,
            "layerTextures": self.layer_textures.len(),
            "lastScene": self.last_scene.is_some(),
            "texelCapacity": self.texel_capacity * 16,
        })
    }
    /// A preparer of scenes drawn for one frame each (a batch of captures): an image's texture holds no level larger than
    /// the scene samples. (An image that grows on the screen would be uploaded again at each level, so a window's
    /// preparer uploads the whole chain once.)
    pub fn drawing_once(mut self) -> Self {
        self.drawn_levels_only = true;
        self
    }
    pub fn reset_resources(&mut self) {
        self.retired
            .extend(self.textures.values().flatten().map(|v| v.id));
        self.textures.clear();
        self.texture_bytes = 0;
        self.texture_keys.clear();
        self.tiled.clear();
        self.layer_textures.clear();
        self.node_cache.clear();
        self.group_cache.clear();
        let limit = self.image_cache.limit();
        self.image_cache = Default::default();
        if let Some(limit) = limit {
            self.image_cache.limit_to(limit);
        }
        self.text_cache.clear();
        self.stroke_coverage.clear();
        self.stroke_coverage_bytes = 0;
        self.pending_coverage.clear();
        self.shadow_alpha.clear();
        self.shadow_alpha_bytes = 0;
        self.pending_shadow_alpha.clear();
        self.layer_misses.clear();
        self.last_scene = None;
        self.drawn.clear();
        self.drawn_before.clear();
        self.walk_retained = false;
        self.shadowed_known = false;
        self.retired.extend(self.gpu_image_cache.clear());
    }
    /// Whether [`Self::prepare`] of `scene` with `assets` has nothing to draw anew (its packet `unchanged`): the same nodes,
    /// layers, header (viewport, background) and fonts as the last packet, with the same assets.
    pub fn unchanged(&self, scene: &SceneStore, assets: &AssetStore) -> bool {
        self.last_scene.as_ref().is_some_and(|(last, revision)| {
            self.retired.is_empty()
                && *revision == assets.render_revision()
                && last.shares_nodes(scene)
                && std::ptr::eq(last.layers(), scene.layers())
                && std::ptr::eq(last.header(), scene.header())
                && std::ptr::eq(last.fonts(), scene.fonts())
                && (scene.header().get("sky").is_none() || self.backdrop_seen == crate::backdrop::revision())
        })
    }

    pub fn prepare(
        &mut self,
        scene: &SceneStore,
        assets: &AssetStore,
    ) -> Result<RenderPacket, DrawError> {
        let prepare_started = Instant::now();
        let _prepare_scope = crate::microprofile::scope("Prepare scene");
        let _memory = crate::memtrace::scope(crate::memtrace::Tag::Prepare);
        self.stats = DrawStats::default();
        self.image_cache.reset_stats();
        let view = scene.viewport();
        // Nothing to draw anew: the same nodes, layers, header (viewport, background) and fonts as the
        // last packet, with the same assets. The renderer keeps that frame (RenderPacket::unchanged).
        let unchanged = self.unchanged(scene, assets);
        let last = self.last_scene.take();
        if let Some((_, revision)) = &last
            && unchanged
        {
            self.stats.unchanged = true;
            self.stats.total_ms = prepare_started.elapsed().as_secs_f64() * 1000.;
            self.last_scene = Some((scene.clone(), *revision));
            let (width, height) = view.device_size();
            return Ok(RenderPacket {
                width,
                height,
                unchanged: true,
                ..Default::default()
            });
        }
        // What changed since the last prepared scene, by node identity
        self.changed_nodes.clear();
        let diffed = match &last {
            Some((last, _)) => {
                if !last.shares_nodes(scene) {
                    let mut old = last.node_arcs().peekable();
                    let mut new = scene.node_arcs().peekable();
                    loop {
                        match (old.peek(), new.peek()) {
                            (None, None) => break,
                            (Some((a, _)), None) => {
                                self.changed_nodes.insert(*a);
                                old.next();
                            }
                            (None, Some((b, _))) => {
                                self.changed_nodes.insert(*b);
                                new.next();
                            }
                            (Some((a, x)), Some((b, y))) => {
                                if a < b {
                                    self.changed_nodes.insert(*a);
                                    old.next();
                                } else if b < a {
                                    self.changed_nodes.insert(*b);
                                    new.next();
                                } else {
                                    if !std::sync::Arc::ptr_eq(x, y) {
                                        self.changed_nodes.insert(*a);
                                    }
                                    old.next();
                                    new.next();
                                }
                            }
                        }
                    }
                }
                true
            }
            None => false,
        };
        // The previous scene lives until this frame is prepared (drawn_before holds its nodes' addresses),
        // then its own nodes are freed off this thread
        let previous_scene = last;
        let view_same = previous_scene.as_ref().is_some_and(|(last, _)| last.viewport() == view);
        self.scale = view.scale;
        self.text_scale = view.glyph_scale;
        self.frame += 1;
        // Text and image records follow the text inputs and their image's stamp (RecordedNode::image_current):
        // an image arriving or changing (a ViewportFrame's pose, every frame) leaves the others
        let stamps = super::node_records::image_stamps_enabled();
        // (glyphs only arriving leave them: records drawn from a fallback glyph hold under their text inputs alone)
        let records_changed = self.node_cache.begin_frame(
            scene.fonts(),
            if stamps { assets.text_revision() } else { assets.render_revision() },
        );
        let assets_changed = records_changed || self.render_revision != Some(assets.render_revision());
        self.render_revision = Some(assets.render_revision());
        self.drawn_before = std::mem::take(&mut self.drawn);
        // Text is drawn from the fonts and glyphs alone: its node entries stay while only images change
        // (R_INTERFACE_TEXT_GLYPH_REVISION=0: dropped at any asset change)
        let text_inputs = if super::text::glyph_revision_enabled() {
            self.text_cache.inputs_changed(scene.fonts(), assets.text_revision(), assets.glyph_arrivals())
        } else if assets_changed {
            super::text::TextInputs::Full
        } else {
            super::text::TextInputs::Same
        };
        self.text_cache.begin_frame(text_inputs);
        if records_changed {
            // Text and image records may draw differently with the new assets; the others stay valid
            // (as in the node record cache, which keeps them too): a node record must not be lost (and its
            // layers rasterized again) when an unrelated image or glyph page arrives
            self.drawn_before.retain(|entry| !entry.asset_dependent);
        }
        self.drawn_cursor = 0;
        self.retired.extend(self.group_cache.begin_frame());
        let (width, height) = view.device_size();
        let mut texels = Vec::with_capacity(self.texel_capacity);
        texels.extend_from_slice(&byte_float_texels());
        self.packet = RenderPacket {
            width,
            height,
            texels,
            retire_textures: std::mem::take(&mut self.retired),
            ..Default::default()
        };
        self.textures_stable = self.packet.retire_textures.is_empty() && !assets_changed;
        self.drawn.reserve(self.drawn_before.len());
        // Nodes with shadows; the exact shadow boxes again when one of them, the draw order or the viewport changed
        let mut shadows_changed = !diffed || !self.shadowed_known;
        if shadows_changed {
            self.shadowed = scene
                .node_arcs()
                .filter(|(_, node)| !array(&node["shadows"]).is_empty())
                .map(|(id, _)| id)
                .collect();
        } else {
            for &id in &self.changed_nodes {
                let had = self.shadowed.contains(&id);
                let has = scene.node(id).is_some_and(|node| !array(&node["shadows"]).is_empty());
                shadows_changed |= had || has;
                if has {
                    self.shadowed.insert(id);
                } else {
                    self.shadowed.remove(&id);
                }
            }
        }
        self.shadowed_known = true;
        let layers_id = scene.layers() as *const Value as usize;
        if shadows_changed || layers_id != self.shadows_layers || !view_same {
            self.exact_shadows = if self.shadowed.is_empty() {
                HashMap::new()
            } else {
                exact_shadow_boxes(scene, self.scale)
            };
        }
        self.shadows_layers = layers_id;
        // Unchanged nodes are drawn from last frame's records by id when nothing else shaped them: the
        // same assets and no exact shadow boxes (they key records); the scale and the screen are in the record context
        self.walk_retained = diffed && !records_changed && self.exact_shadows.is_empty();
        self.stats.changed_nodes = self.changed_nodes.len() as u64;
        self.stats.assets_changed = assets_changed;
        self.stats.walk_retained = self.walk_retained;
        self.stats.exact_shadows = self.exact_shadows.len();
        let mut main = BuildContext::new(FRAME_TARGET, width, height, [0., 0.]);
        if let Some(background) = scene.header().get("background").filter(|v| v.is_array()) {
            let c = color(background, [0.; 3]).map(quantize);
            main.clear = Some([c[0], c[1], c[2], 255]);
        }
        self.backdrop(&mut main, scene, assets, width, height);
        let mut layers: Vec<_> = array(scene.layers()).iter().collect();
        layers.sort_by(|a, b| {
            layer_pass(a).cmp(&layer_pass(b)).then(number(&a["displayOrder"], 0.).total_cmp(&number(&b["displayOrder"], 0.)))
        });
        self.stats.setup_ms = prepare_started.elapsed().as_secs_f64() * 1000.;
        let walk_started = Instant::now();
        for layer in layers {
            self.screen = layer_screen(layer, scene);
            if let Err(error) =
                self.draw_entries(&mut main, array(&layer["draw"]), scene, assets, None)
            {
                // A failed packet never reached the device. Cached upload IDs must not masquerade
                // as resident on the next successful frame.
                self.pending.clear();
                self.rasters_ahead = None;
                self.pending_keys.clear();
                self.pending_text.clear();
                self.pending_coverage.clear();
                self.reset_resources();
                self.retired
                    .extend(self.packet.retire_textures.iter().copied());
                self.stats.total_ms = prepare_started.elapsed().as_secs_f64() * 1000.;
                return Err(error);
            }
        }
        self.stats.walk_ms = walk_started.elapsed().as_secs_f64() * 1000.;
        self.run_pending(&main.batches);
        self.store_coverage();
        self.image_cache.keep_pending_samples();
        let finalize_started = Instant::now();
        self.finish_pass(main);
        self.tile_layers();
        let mut total: usize = self.texture_bytes;
        // Records reused from the display list do not touch their textures: before anything is
        // evicted, every texture this packet draws with is marked used this frame
        if total > 96 << 20 || self.gpu_image_cache.over_budget() {
            let frame = self.frame;
            for batch in self.packet.passes.iter().flat_map(|p| p.batches.iter()) {
                for id in batch
                    .image_slots
                    .iter()
                    .copied()
                    .chain([batch.glyphs, batch.layer])
                    .flatten()
                {
                    if let Some(key) = self.texture_keys.get(&id) {
                        if let Some(texture) = self.textures.get_mut(key).and_then(|v| v.iter_mut().find(|v| v.id == id)) {
                            texture.last = frame;
                        }
                    } else {
                        self.gpu_image_cache.touch(id, frame);
                    }
                }
            }
        }
        if total > 96 << 20 {
            // Down to 80 MB, so the next eviction is some frames away
            let frame = self.frame;
            let retired = &mut self.retired;
            self.textures.retain(|_, list| {
                list.retain(|v| {
                    if total > 80 << 20 && v.last < frame {
                        total -= v.bytes;
                        retired.push(v.id);
                        false
                    } else {
                        true
                    }
                });
                !list.is_empty()
            });
        }
        self.retired.extend(self.gpu_image_cache.evict(self.frame));
        for id in &self.retired {
            self.texture_keys.remove(id);
            self.tiled.remove(id);
        }
        self.texture_bytes = total;
        // Layers the image cache released, or whose texture is gone (a stale entry only holds memory:
        // swept when textures were retired, else every 64 frames)
        if !self.retired.is_empty() || self.frame.is_multiple_of(64) {
            let texture_keys = &self.texture_keys;
            self.layer_textures.retain(|_, (rgba, id)| {
                std::sync::Arc::strong_count(rgba) > 1 && texture_keys.contains_key(id)
            });
        }
        self.stats.record_texels = self.packet.texels.len();
        self.texel_capacity = self.packet.texels.len().next_power_of_two();
        self.stats.passes = self.packet.passes.len();
        self.stats.batches = self.packet.passes.iter().map(|p| p.batches.len()).sum();
        self.stats.instances = self
            .packet
            .passes
            .iter()
            .flat_map(|p| p.batches.iter())
            .map(|b| b.record_offsets.len())
            .sum();
        self.stats.texture_uploads = self.packet.textures.len();
        self.stats.texture_upload_bytes = self
            .packet
            .textures
            .iter()
            .flat_map(|t| t.levels.iter())
            .map(|l| l.bytes.len() as u64)
            .sum();
        for upload in &self.packet.textures {
            let bytes: u64 = upload.levels.iter().map(|l| l.bytes.len() as u64).sum();
            self.stats.upload_bytes_by_class[upload.class as usize] += bytes;
            self.stats.whole_bytes_by_class[upload.class as usize] +=
                upload.tiled.map_or(bytes, |tiled| u64::from(tiled.width) * u64::from(tiled.height) * 4);
        }
        self.stats.retained_texture_bytes = total;
        self.stats.retained_record_bytes = self.node_cache.bytes();
        self.stats.group_field_bytes = self.group_cache.resident_bytes();
        self.stats.image_cache_bytes = self.image_cache.bytes();
        self.stats.image_cache_stats = self.image_cache.stats();
        self.stats.source_texture_bytes = self.gpu_image_cache.bytes();
        self.stats.text_cache_bytes = self.text_cache.bytes();
        self.last_scene = Some((scene.clone(), assets.render_revision()));
        super::drop_later(previous_scene);
        self.stats.targets = self.packet.pool_targets();
        self.stats.finalize_ms = finalize_started.elapsed().as_secs_f64() * 1000.;
        self.stats.total_ms = prepare_started.elapsed().as_secs_f64() * 1000.;
        self.stats.other_ms = (self.stats.total_ms - self.stats.category_ms()).max(0.);
        Ok(std::mem::take(&mut self.packet))
    }
    /// An image layer: a cache hit uploads (or finds) its bytes now, a miss is queued and stored in
    /// the image cache once rasterized.
    pub(crate) fn upload_image_layer(&mut self, planned: super::images::PlannedLayer, class: TextureClass) -> (i32, i32, u32, u32, TextureId) {
        match planned {
            super::images::PlannedLayer::Ready(layer) => {
                let id = self.upload_shared(layer.width, layer.height, &layer.rgba, class);
                (layer.x, layer.y, layer.width, layer.height, id)
            }
            super::images::PlannedLayer::Pending(pending) => {
                let placed = (pending.x, pending.y, pending.width, pending.height);
                if let Some(id) = self.pending_keys.get(&pending.key) {
                    return (placed.0, placed.1, placed.2, placed.3, *id);
                }
                let id = self.texture_id();
                self.pending_keys.insert(pending.key.clone(), id);
                self.queue_raster(PendingRaster {
                    id,
                    width: pending.width,
                    height: pending.height,
                    class,
                    work: RasterWork::Queued(pending.job),
                    image: Some((pending.key, pending.x, pending.y, pending.source, pending.probation)),
                    text: None,
                });
                (placed.0, placed.1, placed.2, placed.3, id)
            }
        }
    }
    /// An image's layer as images::plan_image planned it: a hit (or a turned image's layer) uploaded now, a
    /// snapped image's miss queued with the frame's other layers and shaded beside them
    pub(crate) fn planned_image_layer(&mut self, planned: super::images::PlannedLayer) -> (i32, i32, u32, u32, TextureId) {
        match planned {
            super::images::PlannedLayer::Ready(layer) => {
                let id = self.upload(layer.width, layer.height, layer.rgba.to_vec());
                (layer.x, layer.y, layer.width, layer.height, id)
            }
            pending => self.upload_image_layer(pending, TextureClass::ImageLayer),
        }
    }
    /// A layer kept in the image cache under `key` (content determined by the key): a hit reuses
    /// its texture, a miss queues `raster` with the frame's other layers.
    pub(crate) fn cached_layer(
        &mut self,
        key: String,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        raster: Box<dyn FnOnce() -> Vec<u8> + Send>,
    ) -> (i32, i32, u32, u32, TextureId) {
        self.cached_layer_with(key, x, y, width, height, raster, false)
    }
    /// cached_layer, a miss stored on probation when `probation` (a layer cheap to make again)
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn cached_layer_with(
        &mut self,
        key: String,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        raster: Box<dyn FnOnce() -> Vec<u8> + Send>,
        probation: bool,
    ) -> (i32, i32, u32, u32, TextureId) {
        let class = TextureClass::of_key(&key);
        let planned = match self.image_cache.cached(&key) {
            Some(hit) => {
                verify_layer_hit(&key, &hit.rgba, raster);
                super::images::PlannedLayer::Ready(hit)
            }
            None => super::images::PlannedLayer::Pending(super::images::PendingLayer {
                x: {
                    // R_INTERFACE_DEBUG_LAYER_MISSES=1: every layer-cache miss on stderr (frame, size, key)
                    static LOG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
                    if *LOG.get_or_init(|| std::env::var("R_INTERFACE_DEBUG_LAYER_MISSES").as_deref() == Ok("1")) {
                        eprintln!("layer miss: frame {} {}x{} {}", self.frame, width, height, key.chars().take(400).collect::<String>());
                    }
                    x
                },
                y,
                width,
                height,
                key,
                source: NO_SOURCE.with(|s| s.clone()),
                job: raster,
                probation: probation || self.redrawn_layer(),
            }),
        };
        self.upload_image_layer(planned, class)
    }
    /// upload() for a layer whose bytes live in a shared allocation: the texture made from that
    /// allocation before is reused while it is resident (marked used this frame), else upload().
    pub(crate) fn upload_shared(&mut self, width: u32, height: u32, rgba: &std::sync::Arc<[u8]>, class: TextureClass) -> TextureId {
        let address = rgba.as_ptr() as usize;
        if let Some((kept, id)) = self.layer_textures.get(&address)
            && std::sync::Arc::ptr_eq(kept, rgba)
        {
            let id = *id;
            let frame = self.frame;
            let resident = self.texture_keys.get(&id).and_then(|key| self.textures.get_mut(key)).and_then(|list| list.iter_mut().find(|v| v.id == id));
            if let Some(texture) = resident {
                texture.last = frame;
                self.stats.upload_cache_hits += 1;
                return id;
            }
        }
        let id = self.upload_arc(width, height, rgba.clone(), class);
        self.layer_textures.insert(address, (rgba.clone(), id));
        id
    }
    /// Queues a layer's job for run_pending. Once the frame's layers are more than the GUI thread would rasterize itself
    /// they start on the raster pool at once, beside the nodes still to draw: the pool sat idle until the last node was
    /// drawn, and then the GUI thread waited for it, ~5 ms of each frame that resizes a menu's every layer (FREEZE-1).
    /// R_INTERFACE_RASTER_AHEAD=0: all started after the last node.
    fn queue_raster(&mut self, raster: PendingRaster) {
        self.pending.push(raster);
        if !raster_ahead_enabled() {
            return;
        }
        let Some(pool) = raster_pool() else { return };
        if self.rasters_ahead.is_none() {
            let pixels: u64 = self.pending.iter().map(|p| u64::from(p.width) * u64::from(p.height)).sum();
            if self.pending.len() < 2 || pixels < SERIAL_RASTER_PIXELS {
                return;
            }
        }
        let ahead = self.rasters_ahead.get_or_insert_with(super::raster_ahead::RasterAhead::new);
        // (all of them the first time, then the one just queued)
        for p in self.pending.iter_mut().rev() {
            let (kind, cost, width, height) = (raster_kind(p), raster_cost(p), p.width, p.height);
            match std::mem::replace(&mut p.work, RasterWork::Started(0)) {
                RasterWork::Queued(job) => {
                    p.work = RasterWork::Started(ahead.start(pool, cost, Box::new(move || rasterize(kind, width, height, job))));
                }
                started => {
                    p.work = started;
                    break;
                }
            }
        }
    }
    /// Rasterizes the queued layers in parallel and registers them like upload() does.
    fn run_pending(&mut self, open: &[DrawBatch]) {
        self.pending_keys.clear();
        self.pending_text.clear();
        if self.pending.is_empty() {
            return;
        }
        let started = Instant::now();
        // Layers only dropped records (emit) asked for are never drawn: not rasterized
        let mut used: rustc_hash::FxHashSet<TextureId> = Default::default();
        for batch in open.iter().chain(self.packet.passes.iter().flat_map(|p| p.batches.iter())) {
            used.extend(
                batch
                    .image_slots
                    .iter()
                    .copied()
                    .chain([batch.glyphs, batch.layer])
                    .flatten(),
            );
        }
        let before = self.pending.len();
        let mut ahead = self.rasters_ahead.take();
        self.pending.retain(|p| {
            let drawn = used.contains(&p.id);
            if !drawn && let (RasterWork::Started(index), Some(ahead)) = (&p.work, ahead.as_mut()) {
                ahead.cancel(*index);
            }
            drawn
        });
        for p in &self.pending {
            let kind = if p.text.is_some() { 0 } else { raster_slot(p.image.as_ref().map(|image| image.0.as_ref())) };
            self.stats.raster_counts[kind] += 1;
            self.stats.raster_pixels[kind] += u64::from(p.width) * u64::from(p.height);
        }
        self.stats.skipped_rasters += (before - self.pending.len()) as u64;
        if self.pending.is_empty() {
            self.stats.deferred_raster_ms += started.elapsed().as_secs_f64() * 1000.;
            return;
        }
        let _raster_scope = crate::microprofile::scope_detail("Rasterize layers (parallel)", self.pending.len() as u64);
        use rayon::prelude::*;
        let pixels: u64 = self.pending.iter().map(|p| u64::from(p.width) * u64::from(p.height)).sum();
        let serial = !cfg!(feature = "native") || self.pending.len() == 1 || pixels < SERIAL_RASTER_PIXELS;
        let raster = |p: PendingRaster| {
            let kind = raster_kind(&p);
            let done = match p.work {
                RasterWork::Queued(job) => rasterize(kind, p.width, p.height, job),
                RasterWork::Started(_) => unreachable!("a layer started ahead is taken from its list"),
            };
            (p.id, p.width, p.height, p.class, p.image, p.text, done)
        };
        let pending = std::mem::take(&mut self.pending);
        let done: Vec<_> = if let Some(mut ahead) = ahead {
            pending
                .into_iter()
                .map(|p| match p.work {
                    RasterWork::Started(index) => {
                        let done = ahead.take(index, super::sampling::PARALLEL_PIXELS as u64);
                        (p.id, p.width, p.height, p.class, p.image, p.text, done)
                    }
                    RasterWork::Queued(_) => raster(p),
                })
                .collect()
        } else if serial {
            pending.into_iter().map(raster).collect()
        } else if !largest_first_enabled() {
            if let Some(pool) = raster_pool() {
                pool.install(|| pending.into_par_iter().map(raster).collect())
            } else {
                pending.into_par_iter().map(raster).collect()
            }
        } else if let Some(pool) = raster_pool() {
            pool.install(|| largest_first(pending, raster_cost, raster))
        } else {
            largest_first(pending, raster_cost, raster)
        };
        for (id, width, height, class, image, text, Rastered { bytes, key, elapsed }) in done {
            self.stats.pixel_bytes_processed += bytes.len() as u64;
            // One allocation for the caches that keep these pixels and the upload
            let bytes: std::sync::Arc<[u8]> = match bytes {
                LevelBytes::Shared(bytes) => bytes,
                LevelBytes::Owned(bytes) => bytes.into(),
            };
            if let Some((store, pixels)) = text {
                if let Some((_, quads)) = super::text::TextLayerCache::queued_key(&store) {
                    super::carried::made("text", quads, |hash| hash.write_u64(content_hash(width, height, &bytes)));
                }
                self.text_cache.store(store, &pixels, bytes.clone());
                self.layer_textures.insert(bytes.as_ptr() as usize, (bytes.clone(), id));
            }
            if let Some((cache_key, x, y, source, probation)) = image {
                // (a layer of an image is kept by its image's address, which means nothing in another scene: the image's
                // pixels name it here. Where a layer stands is not part of what is kept: a Path2D that moved draws the
                // same layer elsewhere)
                if source.is_empty() {
                    super::carried::made("layer", &cache_key, |hash| hash.write_u64(content_hash(width, height, &bytes)));
                } else if super::carried::remembering() {
                    let named = super::carried::image_key(&cache_key, source.as_ptr() as usize, content_hash(0, 0, &source));
                    super::carried::made("image layer", &named, |hash| hash.write_u64(content_hash(width, height, &bytes)));
                }
                let layer = super::images::ImageLayer {
                    x,
                    y,
                    width,
                    height,
                    rgba: bytes.clone(),
                };
                let at = Instant::now().checked_sub(elapsed).unwrap_or_else(Instant::now);
                let stored = self.image_cache.store_with(cache_key, layer, source, at, probation);
                self.layer_textures.insert(stored.rgba.as_ptr() as usize, (stored.rgba, id));
            }
            self.texture_keys.insert(id, key);
            self.packet.textures.push(TextureUpload {
                id,
                revision: 1,
                format: TextureFormat::Rgba8,
                class,
                tiled: None,
                levels: vec![TextureLevel {
                    width,
                    height,
                    bytes: bytes.clone().into(),
                }],
            });
            self.texture_bytes += bytes.len();
            self.textures.entry(key).or_default().push(CachedTexture {
                id,
                bytes: bytes.len(),
                last: self.frame,
                width,
                height,
                class,
                revision: 1,
                data: bytes,
            });
        }
        self.stats.deferred_raster_ms += started.elapsed().as_secs_f64() * 1000.;
    }
    /// Tiles this packet's new layers (tiles.rs) and writes every layer record its texture's layer size, or none.
    /// A texture that some record reads other than as a layer in slot zero stays whole, and one tiled in an
    /// earlier packet is uploaded whole again.
    fn tile_layers(&mut self) {
        let started = Instant::now();
        let mut whole: rustc_hash::FxHashSet<TextureId> = Default::default();
        {
            let texels = &self.packet.texels;
            let layer_record = |offset: u32| {
                let at = offset as usize;
                texels.get(at + 4).is_some() && texels[at + 2][0] == 18.0 && texels[at + 3][1] == 0.0
            };
            for pass in &self.packet.passes {
                for batch in &pass.batches {
                    let layers = batch.record_offsets.iter().all(|&offset| layer_record(offset));
                    for (slot, id) in batch.image_slots.iter().enumerate() {
                        if let Some(id) = id
                            && (slot != 0 || !layers)
                        {
                            whole.insert(*id);
                        }
                    }
                    whole.extend([batch.glyphs, batch.layer].into_iter().flatten());
                }
            }
        }
        let texture_keys = &self.texture_keys;
        let mut candidates: Vec<&mut TextureUpload> = self
            .packet
            .textures
            .iter_mut()
            .filter(|upload| {
                upload.format == TextureFormat::Rgba8
                    && upload.levels.len() == 1
                    && upload.tiled.is_none()
                    && texture_keys.contains_key(&upload.id)
                    && !whole.contains(&upload.id)
            })
            .collect();
        let tile_one = |upload: &mut &mut TextureUpload| {
            let level = &upload.levels[0];
            if let Some((tiled, width, height, bytes)) = super::tiles::tile(level.width, level.height, &level.bytes) {
                upload.levels[0] = TextureLevel {
                    width,
                    height,
                    bytes: bytes.into(),
                };
                upload.tiled = Some(tiled);
            }
        };
        let bytes: usize = candidates.iter().map(|upload| upload.levels[0].bytes.len()).sum();
        if candidates.len() > 1 && bytes >= 256 * 1024 {
            use rayon::prelude::*;
            candidates.par_iter_mut().for_each(tile_one);
        } else {
            candidates.iter_mut().for_each(tile_one);
        }
        for upload in &self.packet.textures {
            if let Some(tiled) = upload.tiled {
                self.tiled.insert(upload.id, tiled);
                self.stats.tiled_layers += 1;
            }
        }
        if !self.tiled.is_empty() {
            // (in id order: the packet is the same from run to run)
            let mut again: Vec<TextureId> = whole.iter().copied().filter(|id| self.tiled.contains_key(id)).collect();
            again.sort_unstable_by_key(|id| id.0);
            for id in again {
                self.tiled.remove(&id);
                let resident = self.texture_keys.get(&id).and_then(|key| self.textures.get_mut(key)).and_then(|list| list.iter_mut().find(|v| v.id == id));
                let Some(texture) = resident else {
                    continue;
                };
                texture.revision += 1;
                self.packet.textures.push(TextureUpload {
                    id,
                    revision: texture.revision,
                    format: TextureFormat::Rgba8,
                    class: texture.class,
                    tiled: None,
                    levels: vec![TextureLevel {
                        width: texture.width,
                        height: texture.height,
                        bytes: texture.data.clone().into(),
                    }],
                });
                self.stats.untiled_layers += 1;
            }
        }
        // Every layer record takes its texture's layer size at rec(2).yz (zeros: the texture is the layer)
        let packet = &mut self.packet;
        let (passes, texels) = (&packet.passes, &mut packet.texels);
        for batch in passes.iter().flat_map(|pass| pass.batches.iter()) {
            let Some(id) = batch.image_slots[0] else {
                continue;
            };
            let size = self.tiled.get(&id).map_or([0.; 2], |tiled| [tiled.width as f32, tiled.height as f32]);
            for &offset in &batch.record_offsets {
                let at = offset as usize;
                if texels.get(at + 4).is_none() || texels[at + 2][0] != 18.0 {
                    continue;
                }
                texels[at + 2][1] = size[0];
                texels[at + 2][2] = size[1];
            }
        }
        self.stats.tile_ms = started.elapsed().as_secs_f64() * 1000.;
    }
    /// Keeps the stroke coverage and shadow alpha this frame's rasters computed (stroke_coverage,
    /// shadow_alpha), within their budgets
    fn store_coverage(&mut self) {
        let frame = self.frame;
        for (key, slot) in std::mem::take(&mut self.pending_shadow_alpha) {
            let Some(alpha) = slot.get() else {
                continue;
            };
            super::carried::made("shadow", &key, |hash| hash.write_u64(content_hash(0, 0, alpha)));
            if self.shadow_alpha.contains_key(&key) || alpha.len() > SHADOW_ALPHA_BUDGET / 4 {
                continue;
            }
            self.shadow_alpha_bytes += alpha.len();
            self.shadow_alpha.insert(key, (alpha.clone(), frame));
        }
        if self.shadow_alpha_bytes > SHADOW_ALPHA_BUDGET {
            let mut order: Vec<(u64, String)> =
                self.shadow_alpha.iter().map(|(key, (_, used))| (*used, key.clone())).collect();
            order.sort_unstable();
            for (_, key) in order {
                if self.shadow_alpha_bytes <= SHADOW_ALPHA_BUDGET * 3 / 4 {
                    break;
                }
                if let Some((alpha, _)) = self.shadow_alpha.remove(&key) {
                    self.shadow_alpha_bytes -= alpha.len();
                }
            }
        }
        let frame = self.frame;
        for (key, slot) in std::mem::take(&mut self.pending_coverage) {
            let Some(coverage) = slot.get() else {
                continue;
            };
            super::carried::made("stroke", &key, |hash| coverage.coverage.iter().for_each(|v| hash.write_u32(v.to_bits())));
            if self.stroke_coverage.contains_key(&key) || coverage.bytes() > STROKE_COVERAGE_BUDGET / 4 {
                continue;
            }
            self.stroke_coverage_bytes += coverage.bytes();
            self.stroke_coverage.insert(key, (coverage.clone(), frame));
        }
        if self.stroke_coverage_bytes > STROKE_COVERAGE_BUDGET {
            let mut order: Vec<(u64, String)> =
                self.stroke_coverage.iter().map(|(key, (_, used))| (*used, key.clone())).collect();
            order.sort_unstable();
            for (_, key) in order {
                if self.stroke_coverage_bytes <= STROKE_COVERAGE_BUDGET * 3 / 4 {
                    break;
                }
                if let Some((coverage, _)) = self.stroke_coverage.remove(&key) {
                    self.stroke_coverage_bytes -= coverage.bytes();
                }
            }
        }
    }
    /// A text layer composited with the frame's other deferred rasters, stored in the text cache once
    /// done; a composite of the same quads already queued this frame shares its texture
    fn queue_text(
        &mut self,
        layout: super::text::TextLayout,
        pixels: super::text::TextPixels,
        mut store: super::text::TextStore,
    ) -> TextureId {
        use super::text::TextLayerCache;
        let (hash, key) = TextLayerCache::pending_key(&mut store, &pixels);
        if let Some(indices) = self.pending_text.get(&hash) {
            for &index in indices {
                if let Some((queued, _)) = &self.pending[index].text
                    && TextLayerCache::queued_key(queued).is_some_and(|(_, queued)| queued == key)
                {
                    return self.pending[index].id;
                }
            }
        }
        let id = self.texture_id();
        self.pending_text.entry(hash).or_default().push(self.pending.len());
        self.queue_raster(PendingRaster {
            id,
            width: layout.width,
            height: layout.height,
            class: TextureClass::Text,
            work: RasterWork::Queued(pixels.job()),
            image: None,
            text: Some((store, pixels)),
        });
        id
    }
    pub(crate) fn texture_id(&mut self) -> TextureId {
        let id = TextureId(self.next_id);
        self.next_id += 1;
        id
    }
    /// The texture of an image composited on the CPU: the resident one with exactly these bytes, else a new one
    pub(crate) fn upload(
        &mut self,
        width: u32,
        height: u32,
        bytes: Vec<u8>,
    ) -> TextureId {
        match self.upload_hit(width, height, &bytes) {
            Ok(id) => id,
            Err(key) => self.upload_miss(width, height, bytes.into(), key, TextureClass::ImageLayer),
        }
    }
    /// upload() of bytes already in a shared allocation (kept, not copied)
    pub(crate) fn upload_arc(
        &mut self,
        width: u32,
        height: u32,
        bytes: std::sync::Arc<[u8]>,
        class: TextureClass,
    ) -> TextureId {
        match self.upload_hit(width, height, &bytes) {
            Ok(id) => id,
            Err(key) => self.upload_miss(width, height, bytes, key, class),
        }
    }
    /// The resident texture with exactly these bytes, marked used this frame; else their content key
    fn upload_hit(&mut self, width: u32, height: u32, bytes: &[u8]) -> Result<TextureId, u64> {
        let upload_started = Instant::now();
        let _upload_scope = crate::microprofile::scope_detail("Upload (hash)", bytes.len() as u64);
        self.stats.pixel_bytes_processed += bytes.len() as u64;
        let key = content_hash(width, height, bytes);
        if let Some(item) = self.textures.get_mut(&key).and_then(|items| {
            items.iter_mut().find(|v| {
                v.width == width && v.height == height && *v.data == *bytes
            })
        }) {
            item.last = self.frame;
            self.stats.upload_cache_hits += 1;
            self.stats.upload_ms += upload_started.elapsed().as_secs_f64() * 1000.;
            return Ok(item.id);
        }
        self.stats.upload_ms += upload_started.elapsed().as_secs_f64() * 1000.;
        Err(key)
    }
    fn upload_miss(&mut self, width: u32, height: u32, bytes: std::sync::Arc<[u8]>, key: u64, class: TextureClass) -> TextureId {
        let upload_started = Instant::now();
        let id = self.texture_id();
        self.texture_keys.insert(id, key);
        self.packet.textures.push(TextureUpload {
            id,
            revision: 1,
            format: TextureFormat::Rgba8,
            class,
            tiled: None,
            levels: vec![TextureLevel {
                width,
                height,
                bytes: bytes.clone().into(),
            }],
        });
        self.texture_bytes += bytes.len();
        self.textures.entry(key).or_default().push(CachedTexture {
            id,
            bytes: bytes.len(),
            last: self.frame,
            width,
            height,
            class,
            revision: 1,
            data: bytes,
        });
        self.stats.upload_ms += upload_started.elapsed().as_secs_f64() * 1000.;
        id
    }
    pub(crate) fn begin(
        &mut self,
        bounds: [f64; 4],
        clip: Option<[f64; 4]>,
        kind: u32,
    ) -> usize {
        let start = self.packet.texels.len();
        self.push(bounds);
        self.push(clip.unwrap_or(NO_CLIP));
        self.push([kind as f64, 0., 0., 0.]);
        start
    }
    pub(crate) fn push(&mut self, v: [f64; 4]) {
        self.packet.texels.push(v.map(|n| n as f32));
    }
    /// Whether a record with these bounds and clip would be dropped by emit (it draws nothing)
    pub(crate) fn culled(ctx: &BuildContext, bounds: [f64; 4], clip: Option<[f64; 4]>) -> bool {
        let b = bounds.map(|v| v as f32);
        let c = clip.unwrap_or(NO_CLIP).map(|v| v as f32);
        let (w, h) = (ctx.width as f32, ctx.height as f32);
        b[2] <= b[0]
            || b[3] <= b[1]
            || b[2] <= c[0]
            || b[0] >= c[2]
            || b[3] <= c[1]
            || b[1] >= c[3]
            || b[2] <= 0.
            || b[3] <= 0.
            || b[0] >= w
            || b[1] >= h
    }
    pub(crate) fn emit(&mut self, ctx: &mut BuildContext, start: usize, mut bindings: DrawBatch) {
        // A record none of whose pixels can pass its clip or lie on its target draws nothing (the
        // shader draws pixel centres inside the quad [x0, x1) x [y0, y1) that pass the clip test
        // clip.xy <= centre < clip.zw, both in these f32 values): dropped, with its texels
        let b = self.packet.texels[start];
        let c = self.packet.texels[start + 1];
        let (w, h) = (ctx.width as f32, ctx.height as f32);
        if self.cull_records
            && (b[2] <= b[0]
            || b[3] <= b[1]
            || b[2] <= c[0]
            || b[0] >= c[2]
            || b[3] <= c[1]
            || b[1] >= c[3]
            || b[2] <= 0.
            || b[3] <= 0.
            || b[0] >= w
            || b[1] >= h)
        {
            self.packet.texels.truncate(start);
            self.stats.culled_records += 1;
            return;
        }
        if let Some(last) = ctx.batches.last_mut()
            && last.image_slots == bindings.image_slots
            && last.glyphs == bindings.glyphs
            && last.layer == bindings.layer
            && last.blend == bindings.blend
        {
            last.record_offsets.push(start as u32);
            return;
        }
        bindings.record_offsets.push(start as u32);
        ctx.batches.push(bindings);
    }
    pub(crate) fn finish_pass(&mut self, ctx: BuildContext) {
        self.packet.passes.push(RenderPass {
            target: ctx.target,
            width: ctx.width,
            height: ctx.height,
            clear: ctx.clear,
            batches: ctx.batches,
        });
    }
    pub(crate) fn draw_entries(
        &mut self,
        ctx: &mut BuildContext,
        entries: &[Value],
        scene: &SceneStore,
        assets: &AssetStore,
        skip_group: Option<u64>,
    ) -> Result<(), DrawError> {
        for entry in entries {
            if entry.is_object() {
                self.draw_group(ctx, entry, scene, assets)?;
                continue;
            }
            let id = entry.as_i64().unwrap_or(0);
            // A node the same as when last frame drew it here: its records again, without reading it
            if id > 0 && self.walk_retained && !self.changed_nodes.contains(&(id as u64)) {
                let context = self.whole_node(ctx, skip_group == Some(id as u64));
                if let Some(index) = self.drawn_id_hit(id as u64, &context, assets) {
                    let before = &self.drawn_before[index];
                    before.records.append_to(&mut self.packet.texels, &mut ctx.batches);
                    let again = DrawnNode {
                        id: before.id,
                        node: before.node,
                        context,
                        records: before.records.clone(),
                        asset_dependent: before.asset_dependent,
                    };
                    self.drawn.push(again);
                    self.stats.node_cache_hits += 1;
                    self.stats.display_list_hits += 1;
                    self.stats.retained_walk_hits += 1;
                    continue;
                }
            }
            let Some(owner) = scene.node_arc(id.unsigned_abs()) else {
                continue;
            };
            let node = owner.as_ref();
            if left_out(node, self.screen) {
                // (kept like the others, so that one that stays out isn't read again every frame)
                if id > 0 {
                    let context = self.whole_node(ctx, skip_group == Some(id as u64));
                    self.draws_nothing(id as u64, owner, context);
                }
                continue;
            }
            if id < 0 {
                self.draw_post(ctx, node, assets)?
            } else {
                let owned_started = Instant::now();
                self.draw_owned(ctx, (id as u64, owner), scene, assets, skip_group == Some(id as u64), NodePart::All)?;
                self.stats.draw_node_ms += owned_started.elapsed().as_secs_f64() * 1000.;
            }
        }
        Ok(())
    }
    /// The context of a whole node's records in the walk, without exact shadow boxes
    fn whole_node(&self, ctx: &BuildContext, in_group: bool) -> super::node_records::RecordContext {
        super::node_records::RecordContext {
            origin: ctx.origin,
            target_size: [ctx.width, ctx.height],
            scale: self.scale,
            text_scale: self.text_scale,
            in_group,
            screen: self.screen,
            part: NodePart::All,
            shadows: 0,
        }
    }
    /// Keeps empty records for a node that draws nothing
    fn draws_nothing(&mut self, id: u64, owner: &std::sync::Arc<Value>, context: super::node_records::RecordContext) {
        use super::node_records::RecordedNode;
        static EMPTY: std::sync::OnceLock<std::sync::Arc<RecordedNode>> = std::sync::OnceLock::new();
        let records = EMPTY
            .get_or_init(|| std::sync::Arc::new(RecordedNode::capture(&[], &[], 0).expect("empty records")))
            .clone();
        self.stats.offscreen_nodes += 1;
        self.drawn.push(DrawnNode {
            id,
            node: std::sync::Arc::as_ptr(owner) as usize,
            context,
            records,
            asset_dependent: false,
        });
    }
    pub(crate) fn draw_node(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
        scene: &SceneStore,
        assets: &AssetStore,
        in_group: bool,
    ) -> Result<(), DrawError> {
        self.draw_node_parts(ctx, node, scene, assets, in_group, NodePart::All)
    }
    pub(crate) fn draw_node_parts(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
        scene: &SceneStore,
        assets: &AssetStore,
        in_group: bool,
        part: NodePart,
    ) -> Result<(), DrawError> {
        let id = node["id"].as_u64().unwrap_or(0);
        let owner = scene.node_arc(id).filter(|arc| std::ptr::eq(arc.as_ref(), node));
        let Some(owner) = owner else {
            return self.draw_node_uncached(ctx, node, scene, assets, in_group, part);
        };
        self.draw_owned(ctx, (id, owner), scene, assets, in_group, part)
    }
    /// draw_node_parts for a node the scene holds (`owner`, by its `id`), through the node record cache
    fn draw_owned(
        &mut self,
        ctx: &mut BuildContext,
        (id, owner): (u64, &std::sync::Arc<Value>),
        scene: &SceneStore,
        assets: &AssetStore,
        in_group: bool,
        part: NodePart,
    ) -> Result<(), DrawError> {
        use super::node_records::{RecordContext, RecordedNode};
        let node = owner.as_ref();
        let context = RecordContext {
            origin: ctx.origin,
            target_size: [ctx.width, ctx.height],
            scale: self.scale,
            text_scale: self.text_scale,
            in_group,
            screen: self.screen,
            part,
            shadows: if ctx.target == FRAME_TARGET && !in_group { self.exact_shadows_hash(node) } else { 0 },
        };
        let cache_started = Instant::now();
        let _cache_scope = crate::microprofile::scope("Draw node");
        // A node wholly outside its clip (a scrolled-out row) draws nothing: its records are empty, found
        // without a cache lookup or insert (a scroll moves hundreds of such rows every frame)
        if part == NodePart::All
            && !in_group
            && ctx.target == FRAME_TARGET
            && ctx.origin == [0., 0.]
            && node_offscreen(node, self.scale, ctx.width, ctx.height)
        {
            self.draws_nothing(id, owner, context);
            self.stats.node_cache_ms += cache_started.elapsed().as_secs_f64() * 1000.;
            return Ok(());
        }
        if let Some(records) = self.drawn_list_hit(owner, &context, assets) {
            records.append_to(&mut self.packet.texels, &mut ctx.batches);
            self.drawn.push(DrawnNode {
                id,
                node: std::sync::Arc::as_ptr(owner) as usize,
                context,
                records,
                asset_dependent: super::node_records::asset_dependent(node, part),
            });
            self.stats.node_cache_hits += 1;
            self.stats.display_list_hits += 1;
            self.stats.node_cache_ms += cache_started.elapsed().as_secs_f64() * 1000.;
            return Ok(());
        }
        let keys = &self.texture_keys;
        let textures = &mut self.textures;
        let gpu_images = &mut self.gpu_image_cache;
        let frame = self.frame;
        if let Some(records) = self.node_cache.get(owner, &context, assets, |id| {
            let Some(key) = keys.get(&id) else {
                return gpu_images.touch(id, frame);
            };
            let Some(item) = textures
                .get_mut(key)
                .and_then(|v| v.iter_mut().find(|v| v.id == id))
            else {
                return false;
            };
            item.last = frame;
            true
        }) {
            records.append_to(&mut self.packet.texels, &mut ctx.batches);
            self.drawn.push(DrawnNode {
                id,
                node: std::sync::Arc::as_ptr(owner) as usize,
                context,
                records,
                asset_dependent: super::node_records::asset_dependent(node, part),
            });
            self.stats.node_cache_hits += 1;
            self.stats.node_cache_ms += cache_started.elapsed().as_secs_f64() * 1000.;
            return Ok(());
        }
        self.stats.node_cache_misses += 1;
        self.stats.node_cache_ms += cache_started.elapsed().as_secs_f64() * 1000.;
        let base = self.packet.texels.len();
        let mut scratch = BuildContext::new(ctx.target, ctx.width, ctx.height, ctx.origin);
        let uncached_started = Instant::now();
        // (a group's children are drawn within: their own records note their own text errors)
        let outer = std::mem::replace(&mut self.text_errored, false);
        let outer_fallback = std::mem::replace(&mut self.text_fallback, false);
        let drawn = self.draw_node_uncached(&mut scratch, node, scene, assets, in_group, part);
        let errored = std::mem::replace(&mut self.text_errored, outer);
        self.text_errored |= errored;
        let fallback = std::mem::replace(&mut self.text_fallback, outer_fallback);
        self.text_fallback |= fallback;
        drawn?;
        self.stats.prepared_node_ms += uncached_started.elapsed().as_secs_f64() * 1000.;
        let capture_started = Instant::now();
        let mut records =
            RecordedNode::capture(&self.packet.texels[base..], &scratch.batches, base as u32)
                .map_err(anyhow::Error::msg)?;
        // What the node's image gives now, which its records hold for (any part: a ViewportFrame's fill and border
        // follow whether its picture is there)
        if stamps_enabled_for(node) {
            records.image = node["image"]["uri"].as_str().map(|uri| (std::sync::Arc::from(uri), assets.image_stamp(uri)));
        }
        if errored && super::node_records::image_stamps_enabled() {
            records.revision = Some(assets.render_revision());
        }
        if fallback && super::node_records::image_stamps_enabled() {
            records.text_inputs = Some(assets.text_inputs_revision());
        }
        self.packet.texels.truncate(base);
        let records = std::sync::Arc::new(records);
        records.append_to(&mut self.packet.texels, &mut ctx.batches);
        self.stats.record_capture_ms += capture_started.elapsed().as_secs_f64() * 1000.;
        let insert_started = Instant::now();
        self.drawn.push(DrawnNode {
            id,
            node: std::sync::Arc::as_ptr(owner) as usize,
            context,
            records: records.clone(),
            asset_dependent: super::node_records::asset_dependent(node, part),
        });
        self.node_cache.insert(owner, &context, records);
        self.stats.record_insert_ms += insert_started.elapsed().as_secs_f64() * 1000.;
        Ok(())
    }
    /// drawn_list_hit by node id, for a node whose identity is unchanged since last frame's scene
    fn drawn_id_hit(
        &mut self,
        id: u64,
        context: &super::node_records::RecordContext,
        assets: &AssetStore,
    ) -> Option<usize> {
        const WINDOW: usize = 32;
        let end = (self.drawn_cursor + WINDOW).min(self.drawn_before.len());
        let index = (self.drawn_cursor..end).find(|&i| {
            let entry = &self.drawn_before[i];
            entry.id == id && entry.context == *context
        })?;
        let entry = &self.drawn_before[index];
        // Last frame's records use textures its packet kept (eviction spares them); only a texture
        // retired since can be missing
        let resident = self.textures_stable
            || entry
                .records
                .texture_ids
                .iter()
                .all(|id| self.texture_keys.contains_key(id) || self.gpu_image_cache.contains(*id));
        if !resident || !entry.records.image_current(assets) {
            return None;
        }
        self.drawn_cursor = index + 1;
        Some(index)
    }
    /// Last frame's records for `owner` drawn with `context`, found at (or a little after) the display
    /// list position this frame has reached; their textures must still be resident.
    fn drawn_list_hit(
        &mut self,
        owner: &std::sync::Arc<Value>,
        context: &super::node_records::RecordContext,
        assets: &AssetStore,
    ) -> Option<std::sync::Arc<super::node_records::RecordedNode>> {
        const WINDOW: usize = 32;
        let pointer = std::sync::Arc::as_ptr(owner);
        let end = (self.drawn_cursor + WINDOW).min(self.drawn_before.len());
        let index = (self.drawn_cursor..end).find(|&i| {
            let entry = &self.drawn_before[i];
            entry.node == pointer as usize && entry.context == *context
        })?;
        let entry = &self.drawn_before[index];
        let resident = entry
            .records
            .texture_ids
            .iter()
            .all(|id| self.texture_keys.contains_key(id) || self.gpu_image_cache.contains(*id));
        if !resident || !entry.records.image_current(assets) {
            return None;
        }
        self.drawn_cursor = index + 1;
        Some(entry.records.clone())
    }
    fn draw_node_uncached(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
        scene: &SceneStore,
        assets: &AssetStore,
        in_group: bool,
        part: NodePart,
    ) -> Result<(), DrawError> {
        let previous = std::mem::replace(&mut self.layer_node, node["id"].as_u64().unwrap_or(0));
        self.group_cache.fringe = node["fringe"] == true;
        let result = self.draw_node_body(ctx, node, scene, assets, in_group, part);
        self.group_cache.fringe = false;
        self.layer_node = previous;
        result
    }
    /// Whether a layer missing the image cache now belongs to a node redrawn since its layers first missed
    /// (in an earlier frame): an animated node's layers (a gradient resized every frame, a stroke shaken to
    /// random places) are mostly one-offs, cached on probation so they do not push the reused layers out.
    /// A redrawn node's layer that does come back (a shake revisiting a place) is kept the next time it
    /// misses (ImageCache's ghosts).
    fn redrawn_layer(&mut self) -> bool {
        if self.layer_node == 0 {
            return false;
        }
        let frame = self.frame;
        if frame.is_multiple_of(1024) {
            self.layer_misses.retain(|_, (last, _)| *last + 1024 >= frame);
        }
        let entry = self.layer_misses.entry(self.layer_node).or_insert((frame, false));
        if entry.0 != frame {
            *entry = (frame, true);
        }
        entry.1
    }
    fn draw_node_body(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
        scene: &SceneStore,
        assets: &AssetStore,
        in_group: bool,
        part: NodePart,
    ) -> Result<(), DrawError> {
        if node["culled"] == true {
            return Ok(());
        }
        self.stats.nodes_prepared += 1;
        if node["path2d"].is_object() {
            // (a Path2D's node holds its stroke only)
            if part == NodePart::All || part == NodePart::Over {
                self.path2d(ctx, node);
            }
            return Ok(());
        }
        if node["particles2d"].is_object() {
            // (a ParticleEmitter2D's node holds its particles only)
            if part == NodePart::All || part == NodePart::Over {
                self.particles2d(ctx, node, assets);
            }
            return Ok(());
        }
        let physical = physical_rect(node, self.scale);
        let radii = if in_group {
            [0.; 4]
        } else {
            radius(&node["corner"], self.scale)
        };
        // A pure-translation matrix (a Rotation cancelled by an ancestor's) draws its fill and its image
        // like an axis-aligned node's, on snapped edges (images::translated_image_node): an edge half way
        // between two pixels rounds up, where a turned quad leaves its right and bottom tie out
        // (fixtures/image-probe-translated.luau, the 90 and 180 degree cells)
        let moved = if physical.snapped {
            None
        } else {
            super::images::translated_image_node(node)
        };
        if part == NodePart::All || part == NodePart::Under {
            if !in_group {
                self.group_shadows(ctx, node)?;
            }
            // A ViewportFrame's picture holds its fill (viewport_layer); its border is drawn over it ("over")
            if !viewport_layer(node, assets) {
                match &moved {
                    Some(moved) => {
                        self.background_part(ctx, moved, physical_rect(moved, self.scale), radii, in_group, None)?
                    }
                    None => self.background_part(ctx, node, physical, radii, in_group, None)?,
                }
            }
        }
        if part == NodePart::All {
            let image_started = Instant::now();
            let _image_scope = crate::microprofile::scope("Image");
            if node["image"].is_object() {
                self.stats.images += 1;
            }
            let (node, physical) = match &moved {
                Some(moved) => (moved, physical_rect(moved, self.scale)),
                None => (node, physical),
            };
            let r = physical.rect;
            if let Some(uri) = node["image"]["uri"].as_str()
                && let Some(asset) = assets.image(uri)
            {
                if !physical.snapped {
                    self.rotated_image_record(ctx, node, asset, physical, radii);
                } else if !node["gradient"].is_object() {
                    if let Err(error) = self.snapped_image_records(ctx, node, asset, physical, radii) {
                        self.image_left_out(node, &error);
                    }
                } else {
                    let m = node_transform(node, ctx.origin, self.scale);
                    // (a gradient image far larger than the screen is shaded where it shows)
                    let shown = (super::images::image_parts_enabled() && (over_texture_limit(r) || r.w * r.h > super::images::LARGE_IMAGE))
                        .then(|| visible_part(ctx, r, [m[4], m[5]], clip_rect(node, ctx.origin, self.scale)));
                    let ir = super::images::ImageRect {
                        x: r.x,
                        y: r.y,
                        w: r.w,
                        h: r.h,
                        raw: [
                            physical.raw.x,
                            physical.raw.y,
                            physical.raw.w,
                            physical.raw.h,
                        ],
                        snapped: physical.snapped,
                    };
                    if let Some(planned) = super::images::plan_image_part(
                        node,
                        asset,
                        ir,
                        radii,
                        m,
                        self.scale,
                        &mut self.image_cache,
                        super::images::image_pool_enabled(),
                        shown,
                    ) {
                        let (layer_x, layer_y, layer_w, layer_h, id) = self.planned_image_layer(planned);
                        let (tx, ty) = (-ctx.origin[0], -ctx.origin[1]);
                        self.image_layer(
                            ctx,
                            Rect::new(
                                layer_x as f64 + tx,
                                layer_y as f64 + ty,
                                layer_w as f64,
                                layer_h as f64,
                            ),
                            id,
                            clip_rect(node, ctx.origin, self.scale),
                        );
                    }
                }
            }
            self.stats.images_ms += image_started.elapsed().as_secs_f64() * 1000.;
        }
        if part == NodePart::All || part == NodePart::Over {
            // A ViewportFrame's border lies over its picture: an Inset border is not covered by it (Studio
            // 0.747, fixtures/viewport-probe-layer.luau)
            if viewport_layer(node, assets) {
                match &moved {
                    Some(moved) => {
                        self.background_part(ctx, moved, physical_rect(moved, self.scale), radii, in_group, Some(1.))?
                    }
                    None => self.background_part(ctx, node, physical, radii, in_group, Some(1.))?,
                }
            }
            if node["text"].is_object() {
                let text_started = Instant::now();
                let _text_scope = crate::microprofile::scope("Text");
                self.stats.texts += 1;
                // A rich-text <mark> lies under the text's glow (UIShadow Mode = Text): the glow tints it and gives it
                // none (fixtures/shadow-probe-glow-marks.luau's mark cell, Studio 0.747): the marks are drawn first
                match marks_under_glow(node) {
                    Some((marks, rest)) => {
                        self.text_layers(ctx, &marks, scene, assets)?;
                        self.text_shadows(ctx, node, scene, assets)?;
                        self.text_layers(ctx, &rest, scene, assets)?;
                    }
                    None => {
                        self.text_shadows(ctx, node, scene, assets)?;
                        self.text_layers(ctx, node, scene, assets)?;
                    }
                }
                self.stats.text_ms += text_started.elapsed().as_secs_f64() * 1000.;
            }
            if !in_group {
                self.group_inset_shadows(ctx, node)?;
                self.group_strokes(ctx, node)?;
            }
        }
        Ok(())
    }
    /// A Path2D's stroke (path2d.rs): its coverage in its colour, as one layer over the box it covers. The layer
    /// is kept by what it shows relative to its own corner in whole pixels, so a path that moves by whole pixels
    /// (a scroll) reuses it.
    fn path2d(&mut self, ctx: &mut BuildContext, node: &Value) {
        let Some(stroke) = super::path2d::Stroke::of(node) else { return };
        let scale = self.scale;
        let mesh = stroke.mesh(scale);
        let Some([x0, y0, x1, y1]) = super::path2d::Stroke::extent(&mesh) else { return };
        let clip = clip_rect(node, ctx.origin, scale);
        // A box wider or taller than a texture can be keeps the part that shows
        let whole = Rect::new(x0 as f64, y0 as f64, (x1 - x0) as f64, (y1 - y0) as f64);
        let [x0, y0, width, height] = if over_texture_limit(whole) {
            let shown = visible_part(ctx, whole, [-ctx.origin[0], -ctx.origin[1]], clip);
            if shown.w <= 0. || shown.h <= 0. {
                return;
            }
            [shown.x as i64, shown.y as i64, shown.w as i64, shown.h as i64]
        } else {
            [x0, y0, x1 - x0, y1 - y0]
        };
        let (width, height) = (width as u32, height as u32);
        let at = Rect::new(x0 as f64 - ctx.origin[0], y0 as f64 - ctx.origin[1], width as f64, height as f64);
        if Self::culled(ctx, at.bounds(), clip) {
            return;
        }
        let key = format!(
            "path2d:{:032x}:{}{}",
            super::path2d::Stroke::mesh_hash(&mesh, x0, y0),
            super::keys::to_string(&(stroke.thickness, stroke.color, [width, height])).unwrap_or_default(),
            if stroke.samples == 4 { ":s4" } else { "" }
        );
        let key = match &stroke.gradient {
            Some(fill) => format!("{key}:g{}", super::keys::to_string(&fill.key(scale, x0, y0)).unwrap_or_default()),
            None => key,
        };
        let raster = move || {
            let alpha = stroke.coverage(&mesh, x0, y0, width as usize, height as usize);
            stroke.shade_at(&alpha, x0, y0, width as usize, scale)
        };
        let probation = u64::from(width) * u64::from(height) <= 65536;
        let (.., id) = self.cached_layer_with(key, at.x as i32, at.y as i32, width, height, Box::new(raster), probation);
        self.layer(ctx, at, id, clip, 0, &[]);
    }
    /// A ParticleEmitter2D's particles (particles2d.rs), oldest first, each a premultiplied layer over the box it covers.
    /// A layer is kept by what it shows relative to its own corner, so a particle that comes back to the same place and
    /// look reuses it.
    fn particles2d(&mut self, ctx: &mut BuildContext, node: &Value, assets: &AssetStore) {
        let Some(emitter) = super::particles2d::Emitter::of(node) else { return };
        if emitter.items.is_empty() {
            return;
        }
        let Some(asset) = assets.image(&emitter.texture) else { return };
        let stamp = assets.image_stamp(&emitter.texture);
        let levels = std::sync::Arc::new(super::sampling::asset_levels(asset));
        let scale = self.scale;
        let clip = clip_rect(node, ctx.origin, scale);
        for item in &emitter.items {
            let Some(mut layer) = super::particles2d::Layer::of(&emitter, item, scale) else { continue };
            let whole = Rect::new(layer.x as f64, layer.y as f64, f64::from(layer.width), f64::from(layer.height));
            if over_texture_limit(whole) {
                let shown = visible_part(ctx, whole, [-ctx.origin[0], -ctx.origin[1]], clip);
                if shown.w <= 0. || shown.h <= 0. {
                    continue;
                }
                layer = layer.cropped(shown.x as i64, shown.y as i64, shown.w as u32, shown.h as u32);
            }
            let at = Rect::new(layer.x as f64 - ctx.origin[0], layer.y as f64 - ctx.origin[1], f64::from(layer.width), f64::from(layer.height));
            if Self::culled(ctx, at.bounds(), clip) {
                continue;
            }
            let key = format!("particle2d:{stamp:x}:{:016x}:{}x{}", layer.key(), layer.width, layer.height);
            let (width, height) = (layer.width, layer.height);
            let levels = levels.clone();
            let raster = move || layer.raster(&levels);
            let (.., id) = self.cached_layer_with(key, at.x as i32, at.y as i32, width, height, Box::new(raster), true);
            self.layer(ctx, at, id, clip, 0, &[]);
        }
    }
    /// The Sky backdrop under everything, texel for pixel: the header's `sky` drawn by r-object at the frame's
    /// size (crate::backdrop). Without its picture the frame keeps its clear colour (the Grey backdrop).
    fn backdrop(&mut self, ctx: &mut BuildContext, scene: &SceneStore, assets: &AssetStore, width: u32, height: u32) {
        self.backdrop_pending = false;
        self.backdrop_error = None;
        let Some(sky) = scene.header().get("sky").filter(|sky| sky.is_object()) else { return };
        let before = crate::backdrop::revision();
        let found = match self.backdrop_wait {
            Some(timeout) => crate::backdrop::wait(sky, width, height, assets.repo(), timeout),
            None => crate::backdrop::sky(sky, width, height, assets.repo()),
        };
        // (a pending picture's frame is drawn again when the revision moves on)
        self.backdrop_seen = if matches!(found, crate::backdrop::Sky::Pending) { before } else { crate::backdrop::revision() };
        match found {
            crate::backdrop::Sky::Ready(rgba) => {
                let id = self.upload_shared(width, height, &rgba, TextureClass::Layer);
                self.layer(ctx, Rect::new(0., 0., f64::from(width), f64::from(height)), id, None, 0, &[]);
            }
            crate::backdrop::Sky::Pending => self.backdrop_pending = true,
            crate::backdrop::Sky::Failed(error) => self.backdrop_error = Some(error),
        }
    }
    pub(crate) fn layer(
        &mut self,
        ctx: &mut BuildContext,
        r: Rect,
        id: TextureId,
        clip: Option<[f64; 4]>,
        mode: u8,
        selection: &[[f64; 4]],
    ) {
        self.layer_blend(ctx, r, id, clip, mode, selection, BlendMode::Premultiplied);
    }
    /// An image layer (prepare_image: straight bytes) blended like Studio, round((c A + D (255 - A)) / 255),
    /// one rounding (BlendMode::Image)
    pub(crate) fn image_layer(&mut self, ctx: &mut BuildContext, r: Rect, id: TextureId, clip: Option<[f64; 4]>) {
        self.layer_blend(ctx, r, id, clip, 0, &[], BlendMode::Image);
    }
    #[allow(clippy::too_many_arguments)]
    fn layer_blend(
        &mut self,
        ctx: &mut BuildContext,
        r: Rect,
        id: TextureId,
        clip: Option<[f64; 4]>,
        mode: u8,
        selection: &[[f64; 4]],
        blend: BlendMode,
    ) {
        if r.w <= 0. || r.h <= 0. {
            return;
        }
        let start = self.begin(r.bounds(), clip, 18);
        self.push([0.; 4]);
        self.selection(mode, selection);
        let mut b = DrawBatch {
            blend,
            ..DrawBatch::default()
        };
        b.image_slots[0] = Some(id);
        self.emit(ctx, start, b);
    }
    fn selection(&mut self, mode: u8, rects: &[[f64; 4]]) {
        self.push([mode as f64, rects.len() as f64, 0., 0.]);
        for r in rects {
            self.push(*r)
        }
    }
    fn text_quad(&mut self, ctx: &mut BuildContext, quad: TextLayerQuad) {
        let TextLayerQuad {
            rect: r,
            texture: id,
            size: [w, h],
            transform: m,
            clip,
            opacity,
            selection_mode: mode,
            selection,
            hard_edges,
            straight,
        } = quad;
        let start = self.begin(transformed_bounds(m, r, 1.), clip, 15);
        self.push([4., 0., 0., 0.]);
        self.push([0., opacity * 255., if hard_edges { 1. } else { 0. }, if straight { 1. } else { 0. }]);
        self.selection(mode, selection);
        self.packet.texels[start + 2][2] = (self.packet.texels.len() - start) as f32;
        let inv = invert(m);
        let sx = w as f64 / r.w;
        let sy = h as f64 / r.h;
        let [x, y] = apply(m, r.x, r.y).map(f64::floor);
        self.push([inv[0] * sx, inv[1] * sy, inv[2] * sx, inv[3] * sy]);
        self.push([
            (inv[0] * x + inv[2] * y + inv[4] - r.x) * sx,
            (inv[1] * x + inv[3] * y + inv[5] - r.y) * sy,
            x,
            y,
        ]);
        self.push([w as f64, h as f64, 0., 0.]);
        let mut b = DrawBatch::default();
        b.image_slots[0] = Some(id);
        self.emit(ctx, start, b);
    }
    fn solid(&mut self, paint: [f32; 4]) {
        self.packet.texels.push([0., paint[0], paint[1], paint[2]]);
        self.packet.texels.push([paint[3], 0., 0., 0.]);
    }
    fn rect_paint(
        &mut self,
        ctx: &mut BuildContext,
        r: Rect,
        clip: Option<[f64; 4]>,
        paint: [f32; 4],
        hole: Option<Rect>,
    ) {
        if r.w <= 0. || r.h <= 0. {
            return;
        }
        self.rect(ctx, r, clip, paint, hole);
    }
    pub(crate) fn rect(
        &mut self,
        ctx: &mut BuildContext,
        mut r: Rect,
        clip: Option<[f64; 4]>,
        paint: [f32; 4],
        hole: Option<Rect>,
    ) {
        if r.w < 0. {
            r.x += r.w;
            r.w = -r.w
        }
        if r.h < 0. {
            r.y += r.h;
            r.h = -r.h
        }
        if r.w <= 0. || r.h <= 0. {
            return;
        }
        let start = self.begin(r.bounds(), clip, 1);
        self.packet.texels[start + 2][1] = if hole.is_some() { 1. } else { 0. };
        self.push(hole.map_or([0.; 4], Rect::bounds));
        self.solid(paint);
        self.emit(ctx, start, DrawBatch::default());
    }
    /// A turned frame under a UIGradient (Studio 0.747, fixtures/gradient-probe-turned.luau): the pixels whose
    /// centres lie in the turned rect, without a fringe, each shaded where it lies in the frame's own axes like
    /// an unturned one's: the gradient turns with its frame and keeps its steps, its table and the screen's
    /// dither. `parts` are local rects with the colour the gradient multiplies, a later one over an earlier
    /// (the border's outer rect, then the fill); None leaves the rect empty. `radii` round a fill without a border
    /// (a UICorner leaves the border out): the same field under a turned solid fill's coverage (uber.frag.glsl
    /// kindRotated), corners as soft as an unturned fill's that end at the turned rect.
    #[allow(clippy::too_many_arguments)]
    fn turned_gradient_fill(
        &mut self,
        ctx: &mut BuildContext,
        gradient: &Value,
        raw: [f64; 4],
        m: Transform,
        clip: Option<[f64; 4]>,
        a: u8,
        radii: [f64; 4],
        parts: &[(Rect, Option<[f64; 3]>)],
    ) {
        let Some(&(outer, _)) = parts.first() else { return };
        if outer.w <= 0. || outer.h <= 0. {
            return;
        }
        let bounds = transformed_bounds(m, outer, 0.);
        if Self::culled(ctx, bounds, clip) {
            return;
        }
        // (a frame wider or taller than a texture can be: the part that shows)
        let mut shown = Rect::new(bounds[0], bounds[1], bounds[2] - bounds[0], bounds[3] - bounds[1]);
        if over_texture_limit(shown) {
            shown = visible_part(ctx, shown, [0.; 2], clip);
        }
        let (x, y) = (shown.x, shown.y);
        let (w, h) = (shown.w as u32, shown.h as u32);
        if w == 0 || h == 0 {
            return;
        }
        let meshes: Vec<(Rect, Option<super::gradients::GradientMesh>)> = parts
            .iter()
            .map(|(rect, colour)| {
                let mesh = colour.map(|c| {
                    super::gradients::gradient_mesh(gradient, raw, c.map(|v| quantize(v) as f64), a as f64, rect.bounds())
                });
                (*rect, mesh)
            })
            .collect();
        let key = format!(
            "fill-turned:{}",
            super::keys::to_string(&(gradient, raw, parts.iter().map(|(r, c)| (r.bounds(), c)).collect::<Vec<_>>(), a, radii, m, shown.bounds()))
                .unwrap_or_default()
        );
        let to_local = invert(m);
        // Which part a pixel centre is in: the edge functions on the parts' grid corners (geometry.rs grid_inside)
        let origin = ctx.origin;
        // A border (an outer part around a later one) is four strips laid like a pinwheel, each on its own grid
        // corners: the left one holds the top left corner, the top one the top right, the right one the bottom
        // right, the bottom one the bottom left. A pixel centre on the seam of a strip and the part inside it can
        // be in neither (fixtures/group-probe-border.luau Turn2Banded, Turn20Banded: Studio draws nothing there)
        let pinwheel = |outer: Rect, inner: Rect| -> Vec<[[i64; 2]; 4]> {
            let (x0, y0, x1, y1) = (outer.x, outer.y, outer.x + outer.w, outer.y + outer.h);
            let (ix0, iy0, ix1, iy1) = (inner.x, inner.y, inner.x + inner.w, inner.y + inner.h);
            [
                Rect::new(x0, y0, ix0 - x0, iy1 - y0),
                Rect::new(ix0, y0, x1 - ix0, iy0 - y0),
                Rect::new(ix1, iy0, x1 - ix1, y1 - iy0),
                Rect::new(x0, iy1, ix1 - x0, y1 - iy1),
            ]
            .into_iter()
            .filter(|r| r.w > 0. && r.h > 0.)
            .map(|r| grid_quad(m, r, origin))
            .collect()
        };
        let quads: Vec<Vec<[[i64; 2]; 4]>> = parts
            .iter()
            .enumerate()
            .map(|(i, (rect, _))| match parts.get(i + 1) {
                Some((inner, _)) if i == 0 => pinwheel(*rect, *inner),
                _ => vec![grid_quad(m, *rect, origin)],
            })
            .collect();
        let rounded = radii.iter().any(|v| *v > 0.);
        let raster = move || {
            let mut bytes = vec![0; w as usize * h as usize * 4];
            let half = [outer.w / 2., outer.h / 2.];
            let radii = radii.map(|v| v.max(0.).min(half[0]).min(half[1]));
            // (farther in than this no corner reaches)
            let deep = radii.iter().fold(0., |most: f64, r| most.max(*r)) + 3.;
            let place = |i: i64, j: i64| {
                let [lx, ly] = apply(to_local, x + i as f64 + 0.5, y + j as f64 + 0.5);
                [lx - outer.x - half[0], ly - outer.y - half[1]]
            };
            let (side, block) = (super::coverage::own_side(to_local), super::coverage::block_place(x, y));
            for (k, pixel) in bytes.chunks_exact_mut(4).enumerate() {
                let at = [(k % w as usize) as i64, (k / w as usize) as i64];
                let p = place(at[0], at[1]);
                // The quarter of a square corner beside round ones has a hard edge, as the shader's (cornerCoverageBlock)
                let radius = super::coverage::quadrant_radius(p[0] + side[0], p[1] + side[1], radii);
                let covered = if !rounded || radius <= 0. || half[0] - p[0].abs() > deep && half[1] - p[1].abs() > deep {
                    1.
                } else {
                    super::coverage::corner_value(at, half, radius, place, 1., block)
                };
                if covered <= 0. {
                    continue;
                }
                let (px, py) = (x + (k % w as usize) as f64, y + (k / w as usize) as f64);
                let [lx, ly] = apply(to_local, px + 0.5, py + 0.5);
                let (ax, ay) = ((px + origin[0]).round() as i64, (py + origin[1]).round() as i64);
                let Some(index) = (0..meshes.len()).rev().find(|&i| quads[i].iter().any(|q| grid_inside(q, ax, ay))) else { continue };
                let (_, mesh) = &meshes[index];
                let Some(mesh) = mesh else { continue };
                let value = mesh.at_turned([lx, ly], px as i64, py as i64);
                for c in 0..3 {
                    pixel[c] = gpu8(value[c] as f64 / 255.);
                }
                pixel[3] = gpu8(value[3] as f64 / 255. * covered);
            }
            bytes
        };
        let (.., id) = self.cached_layer(key, x as i32, y as i32, w, h, Box::new(raster));
        self.image_layer(ctx, Rect::new(x, y, w as f64, h as f64), id, clip);
    }
    /// A turned fill or border of one colour (under a UIGradient: turned_gradient_fill)
    #[allow(clippy::too_many_arguments)]
    fn rotated_fill(
        &mut self,
        ctx: &mut BuildContext,
        (r, radii): (Rect, [f64; 4]),
        m: Transform,
        clip: Option<[f64; 4]>,
        paint: [f32; 4],
        hole: f64,
        // Whether a UICorner rounds it, of radius 0 too: its edges then end at its quad, as under a UIGradient
        // (turned_gradient_fill)
        cornered: bool,
    ) {
        if r.w <= 0. || r.h <= 0. {
            return;
        }
        let bounds = transformed_bounds(m, r, 2.);
        let extent = transformed_extent(m, r);
        let start = self.begin(bounds, clip, 3);
        for t in local_texels(
            invert(m),
            [bounds[0], bounds[1]],
            [r.x + r.w / 2., r.y + r.h / 2.],
        ) {
            self.push(t)
        }
        let radii = radii.map(|v| v.max(0.).min(r.w / 2.).min(r.h / 2.));
        let quarter = !self.group_cache.fringe
            && ((m[1].abs() < 1e-9 && m[2].abs() < 1e-9) || (m[0].abs() < 1e-9 && m[3].abs() < 1e-9));
        let rounded = radii.iter().any(|v| *v > 0.);
        let hard = cornered && !rounded;
        self.push([
            r.w / 2.,
            r.h / 2.,
            hole,
            ((quarter as u8)
                | ((rounded as u8) << 1)
                | ((hard as u8) << 2)
                // (flag 32: the corners' slope exact, in the screen's axes, not per 2 x 2 block: corner_blocks_enabled)
                | ((!super::coverage::corner_blocks_enabled() as u8) << 5)) as f64,
        ]);
        // A turned quad as the rasterizer holds it: its corners on the 1/256 px grid, clockwise on the screen from
        // the local top left, in 1/256 px (two texels). A pixel whose centre is within a few thousandths of a
        // pixel of an edge is in or out by the sign of the edge function on these, top and left edges
        // included: where the coverage has a step there (no anti-aliasing under a UICorner of radius 0;
        // half and up inside a rounded Frame's straight edge, nothing outside), Studio's pixels follow it
        // (tools/studio/edge-probe-*.luau: 690 of 691 pixel centres within 0.004 px of an edge).
        let origin = ctx.origin;
        let grid = |x: f64, y: f64| {
            let p = apply(m, x, y);
            [((p[0] + origin[0]) * 256.).round() - origin[0] * 256., ((p[1] + origin[1]) * 256.).round() - origin[1] * 256.]
        };
        let flipped = m[0] * m[3] - m[1] * m[2] < 0.;
        let quad = |x0: f64, y0: f64, x1: f64, y1: f64| -> Option<[[f64; 4]; 2]> {
            let (tl, mut tr, br, mut bl) = (grid(x0, y0), grid(x1, y0), grid(x1, y1), grid(x0, y1));
            if flipped {
                std::mem::swap(&mut tr, &mut bl);
            }
            let all = [tl, tr, br, bl];
            // The shader's integer edge function holds 20 bits a difference
            let fits = all.iter().all(|c| c.iter().all(|v| v.abs() < 4_000_000.))
                && all.iter().all(|c| (c[0] - tl[0]).abs() < 500_000. && (c[1] - tl[1]).abs() < 500_000.);
            fits.then_some([[tl[0], tl[1], tr[0], tr[1]], [br[0], br[1], bl[0], bl[1]]])
        };
        let exact = if quarter { None } else { quad(r.x, r.y, r.x + r.w, r.y + r.h) };
        let radii_at = self.packet.texels.len();
        self.push(radii);
        match exact {
            Some(corners) => {
                // Flag 8: texels 7 and 8 hold the quad's grid corners
                self.packet.texels[radii_at - 1][3] += 8.;
                self.push(corners[0]);
                self.push(corners[1]);
            }
            None => {
                self.push(extent);
                self.push(if hole > 0. {
                    transformed_extent(
                        m,
                        Rect::new(r.x + hole, r.y + hole, r.w - 2. * hole, r.h - 2. * hole),
                    )
                } else {
                    [0.; 4]
                });
            }
        }
        self.solid(paint);
        self.emit(ctx, start, DrawBatch::default());
    }
    /// A border stroke inside a square frame, `r` its outer box and `width` its thickness: four bars like those of the frame's old
    /// border, laid like a pinwheel. Unturned they lie on whole pixels, which `m` may then scale into a resampled CanvasGroup's
    /// texture; turned each has a soft edge, so that a see-through stroke shows the seams. In a frame less than two strokes wide or
    /// high they lap over each other or leave a gap, and one that is narrower than the stroke has bars of a negative length, which
    /// reach out of it (data/studio/stroke-border-offset.json)
    #[allow(clippy::too_many_arguments)]
    fn stroke_bars(&mut self, ctx: &mut BuildContext, r: Rect, width: f64, m: Transform, snapped: bool, clip: Option<[f64; 4]>, paint: [f32; 4]) {
        // The edges of the bars from the frame's own sides, so that a thickness far larger than the frame keeps them
        let edges = |from: f64, to: f64| [from, from + width, to - width, to];
        let (x, y) = (edges(r.x, r.x + r.w), edges(r.y, r.y + r.h));
        let open = x[1] < x[2] && y[1] < y[2];
        // A bar ends this far past the canvas at the latest: float32 holds that to 1/1024 px. It is the same for a thickness that
        // is infinite in float32 (`max` and `min` leave out a NaN, for which nothing is drawn)
        const PAST: f64 = 4096.;
        let canvas = [ctx.width, ctx.height].map(|side| [-PAST, side as f64 + PAST]);
        let cut = |v: f64, [from, to]: [f64; 2]| v.max(from).min(to);
        let (x, y) = if snapped {
            let scaled = m[0] != 1. || m[3] != 1.;
            let edge = |v: f64, axis: usize| {
                let v = snap_device(v, self.scale);
                let v = if scaled { super::geometry::texel_edge(v * m[3 * axis] + m[4 + axis]) } else { v + m[4 + axis] };
                cut(v, canvas[axis])
            };
            (x.map(|v| edge(v, 0)), y.map(|v| edge(v, 1)))
        } else {
            let back = invert(m);
            let corners = [[0, 0], [0, 1], [1, 0], [1, 1]].map(|[i, j]| apply(back, canvas[0][i], canvas[1][j]));
            let room = [0, 1].map(|axis| {
                corners.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |[from, to], corner| [from.min(corner[axis]), to.max(corner[axis])])
            });
            (x.map(|v| cut(v, room[0])), y.map(|v| cut(v, room[1])))
        };
        let between = |[x0, x1]: [f64; 2], [y0, y1]: [f64; 2]| Rect::new(x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs());
        if snapped && open {
            self.rect_paint(ctx, between([x[0], x[3]], [y[0], y[3]]), clip, paint, Some(between([x[1], x[2]], [y[1], y[2]])));
            return;
        }
        for bar in [
            between([x[0], x[1]], [y[0], y[2]]),
            between([x[1], x[3]], [y[0], y[1]]),
            between([x[2], x[3]], [y[1], y[3]]),
            between([x[0], x[2]], [y[2], y[3]]),
        ] {
            if snapped {
                self.rect_paint(ctx, bar, clip, paint, None);
            } else if bar.w > 0. && bar.h > 0. {
                self.rotated_fill(ctx, (bar, [0.; 4]), m, clip, paint, 0., false);
            }
        }
    }
    /// `ring`: the border alone (a ViewportFrame whose picture holds its fill, viewport_layer)
    fn background_part(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
        p: PhysicalRect,
        radii: [f64; 4],
        in_group: bool,
        ring: Option<f64>,
    ) -> Result<(), DrawError> {
        let start = Instant::now();
        let _scope = crate::microprofile::scope("Background");
        if node["bg"].is_object() {
            self.stats.backgrounds += 1;
        }
        if ring.is_some() && (in_group || number(&node["border"]["size"], 0.) <= 0.) {
            return Ok(());
        }
        let result = self.background_inner(ctx, node, p, radii, in_group, ring);
        self.stats.background_ms += start.elapsed().as_secs_f64() * 1000.;
        result
    }
    /// The border of a CanvasGroup, drawn on the group's target over its composited texture. Measured on
    /// fixtures/group-probe-border.luau (Studio 0.747): the border lies on the pixels a Frame's border would,
    /// in every BorderMode, turned or not; it is as opaque as the background times the group's opacity
    /// (`opacity`, of 255), takes the group's UIGradient like a Frame's border and not its GroupColor3; the
    /// texture under it holds the fill over the whole rect and the children, which an Inset or Middle border
    /// covers. A UICorner leaves it out, as on a Frame.
    pub(crate) fn group_border(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
        p: PhysicalRect,
        radii: [f64; 4],
        opacity: u8,
    ) -> Result<(), DrawError> {
        if number(&node["border"]["size"], 0.) <= 0. {
            return Ok(());
        }
        self.background_inner(ctx, node, p, radii, false, Some(opacity as f64 / 255.))
    }
    /// `ring`: only the border, its opacity scaled by the value (group_border)
    fn background_inner(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
        p: PhysicalRect,
        radii: [f64; 4],
        in_group: bool,
        ring: Option<f64>,
    ) -> Result<(), DrawError> {
        if !node["bg"].is_object() {
            return Ok(());
        }
        let bg = &node["bg"];
        let mut colour = color(&bg["color"], [1.; 3]);
        if node["interaction"]["bg"].is_array() {
            colour = color(&node["interaction"]["bg"], [255.; 3]).map(|v| v / 255.)
        }
        let a = alpha8((1. - number(&bg["transparency"], 0.)) * ring.unwrap_or(1.));
        if a == 0 {
            return Ok(());
        }
        let m = node_transform(node, ctx.origin, self.scale);
        let clip = clip_rect(node, ctx.origin, self.scale);
        let r = p.rect;
        let gradient = if in_group {
            &Value::Null
        } else {
            &node["gradient"]
        };
        // (a fill or a border without a UIGradient: every one with a gradient is shaded by its GradientMesh)
        let paint_for = |c: [f64; 3]| solid_paint(c, a as f64 / 255.);
        let border = &node["border"];
        // Measured: BorderMode Middle / Inset shrink the fill by B / 2 / B (re-snapped with snap_device); the
        // border wraps the fill out to the snapped fill edges -/+ B, B = BorderSizePixel x DPI, and shares the
        // background's transparency. With a UIGradient the outer edges round ties down, ceil(v - 0.5)
        // (fixtures/gradient-edges.luau). Rotated frames: the fill first, then the border as a ring on top whose
        // inner edge fringes into the fill like its outer edge (fixtures/rotation.luau).
        // A CanvasGroup fills its whole rect in its texture; its border is drawn over the composite
        // (group_border)
        let border_size = if in_group { 0. } else { number(&border["size"], 0.) * self.scale };
        if border_size > 0. && !radii.iter().any(|v| *v > 0.) {
            let inset = if border["mode"] == "Inset" {
                border_size
            } else if border["mode"] == "Middle" {
                border_size / 2.
            } else {
                0.
            };
            let mut fill = Rect::new(r.x + inset, r.y + inset, r.w - 2. * inset, r.h - 2. * inset);
            if !p.snapped && gradient.is_object() {
                // (the border takes the gradient too, as on an unturned frame, and is all there is where it leaves the
                // fill no room)
                let outer = Rect::new(
                    fill.x - border_size,
                    fill.y - border_size,
                    fill.w + 2. * border_size,
                    fill.h + 2. * border_size,
                );
                let raw = [p.raw.x, p.raw.y, p.raw.w, p.raw.h];
                let mut parts = vec![(outer, Some(color(&border["color"], [0.; 3])))];
                if fill.w > 0. && fill.h > 0. {
                    parts.push((fill, ring.is_none().then_some(colour)));
                }
                self.turned_gradient_fill(ctx, gradient, raw, m, clip, a, [0.; 4], &parts);
                return Ok(());
            }
            if !p.snapped {
                if ring.is_none() {
                    self.rotated_fill(
                        ctx,
                        (fill, [0.; 4]),
                        m,
                        clip,
                        paint_for(colour),
                        0.,
                        false,
                    );
                }
                let outer = Rect::new(
                    fill.x - border_size,
                    fill.y - border_size,
                    fill.w + 2. * border_size,
                    fill.h + 2. * border_size,
                );
                self.rotated_fill(
                    ctx,
                    (outer, [0.; 4]),
                    m,
                    clip,
                    paint_for(color(&border["color"], [0.; 3])),
                    border_size,
                    false,
                );
            } else {
                let s = self.scale;
                let snapped = |q: Rect| {
                    let l = snap_device(q.x, s);
                    let t = snap_device(q.y, s);
                    Rect::new(l, t, snap_device(q.x + q.w, s) - l, snap_device(q.y + q.h, s) - t)
                };
                if inset > 0. {
                    fill = snapped(fill)
                }
                let mut outer = snapped(Rect::new(
                    fill.x - border_size,
                    fill.y - border_size,
                    fill.w + 2. * border_size,
                    fill.h + 2. * border_size,
                ));
                if gradient.is_object() {
                    let l = (fill.x - border_size - 0.5).ceil();
                    let t = (fill.y - border_size - 0.5).ceil();
                    outer = Rect::new(
                        l,
                        t,
                        (fill.x + fill.w + border_size - 0.5).ceil() - l,
                        (fill.y + fill.h + border_size - 0.5).ceil() - t,
                    );
                }
                if gradient.is_object() {
                    // Per vertex on the border strips and the fill quad (gradients::border_gradient_pixels)
                    if outer.w <= 0. || outer.h <= 0. {
                        return Ok(());
                    }
                    let gradient = gradient.clone();
                    let raw = [p.raw.x, p.raw.y, p.raw.w, p.raw.h];
                    let border_colour = color(&border["color"], [0.; 3]).map(|v| quantize(v) as f64);
                    let fill_colour = colour.map(|v| quantize(v) as f64);
                    // Straight bytes blended like an image (BlendMode::Image): Studio blends a gradient in
                    // float with one rounding, round((c A + D (255 - A)) / 255)
                    let mut parts = super::gradients::border_gradient_meshes(
                        &gradient,
                        raw,
                        outer,
                        fill,
                        border_colour,
                        fill_colour,
                        a as f64,
                    );
                    if ring.is_some() && fill.w > 0. && fill.h > 0. {
                        // The quad of the fill is the last (border_gradient_meshes)
                        parts.pop();
                    }
                    // The pixels come from the quads' meshes alone (GradientMesh::field): keyed relative
                    // to the layer when every mesh is exact there, so a scrolled frame is rasterized once
                    let origin = [outer.x, outer.y];
                    let local: Option<Vec<_>> = parts
                        .iter()
                        .map(|(bounds, mesh)| {
                            let bounds = [
                                super::gradients::exact_difference(bounds[0], origin[0])?,
                                super::gradients::exact_difference(bounds[1], origin[1])?,
                                super::gradients::exact_difference(bounds[2], origin[0])?,
                                super::gradients::exact_difference(bounds[3], origin[1])?,
                            ];
                            Some((bounds, mesh.local(origin)?))
                        })
                        .collect();
                    let mut key = match local {
                        Some(local) => format!(
                            "gradborder-local:{}",
                            super::keys::to_string(&(local, [outer.w, outer.h], border_colour, fill_colour, a, ring.is_some()))
                                .unwrap_or_default()
                        ),
                        None => format!(
                            "gradborder-straight:{}",
                            super::keys::to_string(&(&gradient, raw, outer.bounds(), fill.bounds(), border_colour, fill_colour, a, ring.is_some()))
                                .unwrap_or_default()
                        ),
                    };
                    // A border wider or taller than a texture can be: the layer holds the part that shows
                    let shown = if over_texture_limit(outer) {
                        let shown = visible_part(ctx, outer, [m[4], m[5]], clip);
                        if shown.w <= 0. || shown.h <= 0. {
                            return Ok(());
                        }
                        key.push_str(&format!(":shown {:?}", [shown.x - outer.x, shown.y - outer.y, shown.w, shown.h]));
                        shown
                    } else {
                        outer
                    };
                    let raster = move || super::gradients::border_gradient_mesh_pixels(&parts, shown);
                    let (.., id) = self.cached_layer(
                        key,
                        shown.x as i32,
                        shown.y as i32,
                        shown.w as u32,
                        shown.h as u32,
                        Box::new(raster),
                    );
                    self.image_layer(ctx, shown.translated(m[4], m[5]), id, clip);
                    return Ok(());
                }
                let hole = if fill.w > 0. && fill.h > 0. {
                    Some(fill.translated(m[4], m[5]))
                } else {
                    None
                };
                self.rect_paint(
                    ctx,
                    outer.translated(m[4], m[5]),
                    clip,
                    paint_for(color(&border["color"], [0.; 3])),
                    hole,
                );
                if ring.is_none() {
                    self.rect_paint(
                        ctx,
                        fill.translated(m[4], m[5]),
                        clip,
                        paint_for(colour),
                        None,
                    );
                }
            }
            return Ok(());
        }
        if ring.is_some() {
            return Ok(());
        }
        if !p.snapped {
            if gradient.is_object() {
                let raw = [p.raw.x, p.raw.y, p.raw.w, p.raw.h];
                self.turned_gradient_fill(ctx, gradient, raw, m, clip, a, radii, &[(r, Some(colour))]);
                return Ok(());
            }
            self.rotated_fill(
                ctx,
                (r, radii),
                m,
                clip,
                paint_for(colour),
                0.,
                !node["corner"].is_null(),
            );
            return Ok(());
        }
        if gradient.is_object() || radii.iter().any(|v| *v > 0.) {
            // A rect wider or taller than a texture can be is always cropped to the part that shows
            let oversized = over_texture_limit(r);
            let crop = if (m[4].fract() == 0. && m[5].fract() == 0.) || oversized {
                visible_part(ctx, r, [m[4], m[5]], clip)
            } else {
                r
            };
            let w = crop.w as u32;
            let h = crop.h as u32;
            if w == 0 || h == 0 {
                return Ok(());
            }
            if Self::culled(ctx, crop.translated(m[4], m[5]).bounds(), clip) {
                return Ok(());
            }
            // A solid fill's pixel depends on its place in the rect only (corner_coverage_region_on_screen):
            // the whole rect's layer, drawn under the same clip, draws the crop's pixels, and is one layer
            // for every crop of it (a row scrolling across the clip edge, equal rows) unless far larger, or
            // larger than a texture can be (a 9255 x 5 px rect is under 65536 px)
            let full = r.w * r.h;
            let crop = if !gradient.is_object()
                && crop != r
                && !oversized
                && r.w.fract() == 0.
                && r.h.fract() == 0.
                && (full <= 4. * crop.w * crop.h || full <= 65536.)
            {
                r
            } else {
                crop
            };
            let (w, h) = (crop.w as u32, crop.h as u32);
            // The screen pixel of the rect's pixel (0, 0): the corners' slopes are taken per 2 x 2 block of screen pixels
            // (coverage::corner_values_at), so a rect's layer depends on which of the four places in a block it starts at
            let screen = [(r.x + m[4]).round() as i64, (r.y + m[5]).round() as i64];
            // (R_INTERFACE_CORNER_BLOCKS=0: the exact slope, the same at every place: no parity in the keys)
            let parity = if super::coverage::corner_blocks_enabled() { screen.map(|v| v.rem_euclid(2)) } else { [0, 0] };
            let gradient = gradient.is_object().then(|| gradient.clone());
            let straight = gradient.is_some();
            let raw = [p.raw.x, p.raw.y, p.raw.w, p.raw.h];
            // The gradient's triangulation and vertex values, from its absolute placement (the pixels come
            // from these alone: GradientMesh::field)
            let mesh = gradient.as_ref().map(|gradient| {
                super::gradients::gradient_mesh(
                    gradient,
                    raw,
                    colour.map(|v| quantize(v) as f64),
                    a as f64,
                    r.bounds(),
                )
            });
            // Without a gradient the pixels depend on the rect's size and the crop within it only; with one, also on the gradient mesh relative to the rect (GradientMesh::local), so a
            // scrolled gradient row is rasterized once, not at every offset
            let local_mesh = mesh.as_ref().and_then(|mesh| mesh.local([r.x, r.y]));
            let key = if let Some(local) = local_mesh {
                format!(
                    "fill-straight-local:{}",
                    super::keys::to_string(&(
                        local,
                        [r.w, r.h],
                        [raw[2], raw[3]],
                        [crop.x - r.x, crop.y - r.y, crop.w, crop.h],
                        colour,
                        a,
                        radii,
                        parity
                    ))
                    .unwrap_or_default()
                )
            } else if gradient.is_none() {
                format!(
                    "fill-local:{}",
                    super::keys::to_string(&(
                        [r.w, r.h],
                        [raw[2], raw[3]],
                        [crop.x - r.x, crop.y - r.y, crop.w, crop.h],
                        colour,
                        a,
                        radii,
                        parity
                    ))
                    .unwrap_or_default()
                )
            } else {
                format!(
                    "fill-straight:{}",
                    super::keys::to_string(&(&gradient, raw, crop.bounds(), r.bounds(), colour, a, radii, parity))
                        .unwrap_or_default()
                )
            };
            let raster = move || {
                if gradient.is_none() {
                    // Corner radii clamp to half the unsnapped short side (coverage::corner_coverage_region_on_screen)
                    let limit = (raw[2].min(raw[3]) / 2.0).max(0.0);
                    return solid_fill_pixels(
                        [r.w as u32, r.h as u32],
                        radii,
                        limit,
                        [(crop.x - r.x) as i32, (crop.y - r.y) as i32],
                        [w, h],
                        (colour, a),
                        screen,
                    );
                }
                let (wu, hu) = (w as usize, h as usize);
                // A horizontal or vertical gradient: its repeated rows or periods, coverage only in the corner bands
                if fill_bands_enabled()
                    && let Some(rows) = mesh.as_ref().and_then(|mesh| mesh.field_by_rows(crop.bounds()))
                {
                    let limit = (raw[2].min(raw[3]) / 2.0).max(0.0);
                    return gradient_fill_bands(
                        &rows,
                        [r.w as u32, r.h as u32],
                        radii,
                        limit,
                        [(crop.x - r.x) as i32, (crop.y - r.y) as i32],
                        [w, h],
                        screen,
                    );
                }
                let field = mesh.as_ref().map(|mesh| mesh.field(crop.bounds()));
                let coverage = if radii.iter().any(|v| *v > 0.) {
                    // Corner radii clamp to half the unsnapped short side (coverage::corner_coverage_region_on_screen)
                    let limit = (raw[2].min(raw[3]) / 2.0).max(0.0);
                    fill_coverage(
                        [r.w as u32, r.h as u32],
                        radii,
                        limit,
                        [(crop.x - r.x) as i32, (crop.y - r.y) as i32],
                        [w, h],
                        screen,
                    )
                } else {
                    vec![1.; w as usize * h as usize]
                };
                let mut bytes = vec![0; wu * hu * 4];
                // (a field's colours are whole levels: their bytes are read from a table)
                let levels = super::gradients::level_bytes();
                let shade = |k: usize, pixel: &mut [u8]| {
                    pixel[3] = match &field {
                        Some(v) if coverage[k] == 1. => levels.byte(v[k * 4 + 3]),
                        field => gpu8(field.as_ref().map_or(a as f64, |v| v[k * 4 + 3] as f64) / 255. * coverage[k]),
                    };
                    for c in 0..3 {
                        pixel[c] = field.as_ref().map_or_else(|| quantize(colour[c]), |v| levels.byte(v[k * 4 + c]));
                    }
                };
                // Equal inputs shade to equal bytes: a row like the one before it, as a gradient varying along one
                // axis makes every row, is copied
                let same = |k: usize, before: usize, n: usize| {
                    coverage[k..k + n] == coverage[before..before + n]
                        && field.as_ref().is_none_or(|v| v[k * 4..(k + n) * 4] == v[before * 4..(before + n) * 4])
                };
                let shade_rows = |top: usize, rows: &mut [u8]| {
                    for j in 0..rows.len() / (wu * 4) {
                        let k = (top + j) * wu;
                        let (done, row) = rows.split_at_mut(j * wu * 4);
                        let row = &mut row[..wu * 4];
                        if j > 0 && same(k, k - wu, wu) {
                            row.copy_from_slice(&done[(j - 1) * wu * 4..]);
                            continue;
                        }
                        for (i, pixel) in row.chunks_exact_mut(4).enumerate() {
                            shade(k + i, pixel);
                        }
                    }
                };
                if super::sampling::parallel_rows(wu * hu) {
                    use rayon::prelude::*;
                    let band = (super::sampling::PARALLEL_PIXELS / wu).max(1);
                    bytes
                        .par_chunks_mut(band * wu * 4)
                        .enumerate()
                        .for_each(|(i, rows)| shade_rows(i * band, rows));
                } else {
                    shade_rows(0, &mut bytes);
                }
                // A gradient fill stays straight and is blended like an image (round 9, a history list's
                // stacked fades: Studio rounds once, in float; premultiplied bytes drifted a level per faint
                // layer)
                bytes
            };
            let (.., id) = self.cached_layer(key, crop.x as i32, crop.y as i32, w, h, Box::new(raster));
            if straight {
                self.image_layer(ctx, crop.translated(m[4], m[5]), id, clip);
            } else {
                self.layer(ctx, crop.translated(m[4], m[5]), id, clip, 0, &[]);
            }
        } else {
            self.rect(
                ctx,
                r.translated(m[4], m[5]),
                clip,
                solid_paint(colour, a as f64 / 255.),
                None,
            )
        }
        Ok(())
    }
    /// A hash of the node's exact shadow boxes for the node record key (0: none)
    fn exact_shadows_hash(&self, node: &Value) -> u64 {
        if self.exact_shadows.is_empty() {
            return 0;
        }
        let id = node["id"].as_u64().unwrap_or(0);
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let mut any = false;
        for index in 0..array(&node["shadows"]).len() {
            if let Some(b) = self.exact_shadows.get(&(id, index)) {
                any = true;
                index.hash(&mut hasher);
                b.map(f64::to_bits).hash(&mut hasher);
            }
        }
        if any { hasher.finish() | 1 } else { 0 }
    }
    pub(crate) fn group_shadows(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
    ) -> Result<(), DrawError> {
        let start = Instant::now();
        let _scope = crate::microprofile::scope("Shadows");
        self.stats.shadows += array(&node["shadows"]).len() as u64;
        let result = self.group_shadows_inner(ctx, node, false);
        self.stats.shadows_ms += start.elapsed().as_secs_f64() * 1000.;
        result
    }
    /// The node's UIShadows with Mode = Text: under its text, over its fill and image
    /// A text node's layers (glyphs, strokes, marks, underlines; its selection and caret), drawn from its text plan
    fn text_layers(&mut self, ctx: &mut BuildContext, node: &Value, scene: &SceneStore, assets: &AssetStore) -> Result<(), DrawError> {
        let (hits, node_hits, misses) =
            (self.text_cache.hits, self.text_cache.node_hits, self.text_cache.misses);
        use super::text::TextPlan;
        // Text laid out at another scale (`--glyph-scale`) is drawn from its layers at that scale, magnified
        let k = self.scale / self.text_scale;
        let plan = match self.text_cache.plan(node, scene.fonts(), assets, self.text_scale) {
            Ok(plan) => plan,
            Err(_) if assets.pending_count() > 0 => {
                self.text_errored = true;
                TextPlan::Layers(Vec::new())
            }
            Err(e) if self.skip_failed_text => {
                self.text_errored = true;
                self.text_failed(&e);
                TextPlan::Layers(Vec::new())
            }
            Err(e) => return Err(e.into()),
        };
        self.text_fallback |= self.text_cache.drew_from_fallback();
        self.stats.text_cache_hits += self.text_cache.hits - hits;
        self.stats.text_node_hits += self.text_cache.node_hits - node_hits;
        self.stats.text_cache_misses += self.text_cache.misses - misses;
        let layers: Vec<(super::text::TextQuad, TextureId)> = match plan {
            TextPlan::Layers(quads) => quads
                .into_iter()
                .map(|q| {
                    // A cached layer is one shared allocation: its texture is found without hashing it
                    let id = self.upload_shared(q.width, q.height, &q.rgba, TextureClass::Text);
                    (magnified(q, k), id)
                })
                .collect(),
            TextPlan::Composite { layout, pixels, store } => {
                // Drawn as layer() below (an unrotated text layer): not composited when that record
                // would be dropped (the cache keeps its quads for when it is drawn)
                let m = node_transform(node, ctx.origin, self.scale);
                let at = Rect::new(layout.x * k, layout.y * k, layout.w * k, layout.h * k).translated(m[4], m[5]);
                if m[..4] == [1., 0., 0., 1.]
                    && layout.w * k == layout.width as f64
                    && layout.h * k == layout.height as f64
                    && Self::culled(ctx, at.bounds(), text_clip_rect(node, ctx.origin, self.scale))
                {
                    self.text_cache.defer(store, pixels);
                    Vec::new()
                } else {
                    let id = self.queue_text(layout, pixels, store);
                    vec![(magnified(super::text::layer_quad(layout, NO_SOURCE.with(|s| s.clone())), k), id)]
                }
            }
        };
        for (q, id) in layers {
            let mut m = node_transform(node, ctx.origin, self.scale);
            if q.translation_only {
                m = [1., 0., 0., 1., m[4], m[5]];
            }
            if let Some(shear) = q.shear {
                m = sheared(m, shear);
            }
            let clip = text_clip_rect(node, ctx.origin, self.scale);
            let qr = Rect::new(q.x, q.y, q.w, q.h);
            let selection: Vec<_> = q
                .selection_rects
                .iter()
                .map(|r| [r[0] + m[4], r[1] + m[5], r[2] + m[4], r[3] + m[5]])
                .collect();
            // A layer is drawn texel for texel: only where it starts on a whole pixel. Text in a turned
            // CanvasGroup's texture is a rotated node under the identity (groups.rs localized), its quads at
            // the unrounded pens: Studio resamples them there as it does on the screen
            // (fixtures/text-probe-groupturned-even.luau)
            let at = qr.translated(m[4], m[5]);
            if m == [1., 0., 0., 1., m[4], m[5]]
                && q.opacity == 1.
                && q.w == q.width as f64
                && q.h == q.height as f64
                && at.x.fract() == 0.
                && at.y.fract() == 0.
            {
                // (a composite text layer holds straight colour and blends as Studio blends text: TextQuad::straight)
                let blend = if q.straight { BlendMode::Image } else { BlendMode::Premultiplied };
                self.layer_blend(ctx, at, id, clip, q.selection_mode, &selection, blend);
            } else {
                self.text_quad(
                    ctx,
                    TextLayerQuad {
                        rect: qr,
                        texture: id,
                        size: [q.width, q.height],
                        transform: m,
                        clip,
                        opacity: q.opacity,
                        selection_mode: q.selection_mode,
                        selection: &selection,
                        hard_edges: true,
                        straight: q.straight,
                    },
                );
            }
        }
        Ok(())
    }
    fn text_shadows(&mut self, ctx: &mut BuildContext, node: &Value, scene: &SceneStore, assets: &AssetStore) -> Result<(), DrawError> {
        let mut shadows: Vec<&Value> = array(&node["shadows"])
            .iter()
            .filter(|s| s["mode"] == "Text" && number(&s["transparency"], 0.) < 1.)
            .collect();
        if shadows.is_empty() || !node["text"].is_object() {
            return Ok(());
        }
        // (its glyph lookups do not say whether a fallback key gave one)
        self.text_fallback = true;
        shadows.sort_by(|a, b| number(&a["zIndex"], 0.).total_cmp(&number(&b["zIndex"], 0.)));
        for shadow in shadows {
            let rgb = color(&shadow["color"], [0.; 3]).map(|c| stop_byte(c) as f64);
            let opacity = (1. - number(&shadow["transparency"], 0.)).clamp(0., 1.);
            let width = number(&shadow["blur"], 0.).max(0.) * self.text_scale;
            let k = self.scale / self.text_scale;
            // (the Offset, fraction and all, is rounded with the letters; a turned label's turns with it: text.rs text_shadow)
            let offset = [component(&shadow["offset"], 0, 0.), component(&shadow["offset"], 1, 0.)];
            let by = if node["matrix"].is_array() { super::text::turned_offset(node, offset) } else { [0.; 2] };
            let size = shadow["size"].as_f64().filter(|size| *size > 0.);
            let quads = match super::text::text_shadow(node, scene.fonts(), assets, self.text_scale, rgb, opacity, width, offset.map(|v| v / k), size) {
                Ok(quads) => quads,
                Err(_) if assets.pending_count() > 0 => {
                    self.text_errored = true;
                    Vec::new()
                }
                Err(e) if self.skip_failed_text => {
                    self.text_errored = true;
                    self.text_failed(&e);
                    Vec::new()
                }
                Err(e) => return Err(e.into()),
            };
            for q in quads {
                let id = self.upload_shared(q.width, q.height, &q.rgba, TextureClass::Shadow);
                let q = magnified(q, k);
                let mut m = node_transform(node, ctx.origin, self.scale);
                m[4] += by[0];
                m[5] += by[1];
                if q.translation_only {
                    // (a turned label's glow made in device space: text.rs field_glow)
                    m = [1., 0., 0., 1., m[4], m[5]];
                }
                if let Some(shear) = q.shear {
                    m = sheared(m, shear);
                }
                let clip = text_clip_rect(node, ctx.origin, self.scale);
                let qr = Rect::new(q.x, q.y, q.w, q.h);
                if m == [1., 0., 0., 1., m[4], m[5]] && q.opacity == 1. && q.w == q.width as f64 && q.h == q.height as f64 {
                    let blend = if q.straight { BlendMode::Image } else { BlendMode::Premultiplied };
                    self.layer_blend(ctx, qr.translated(m[4], m[5]), id, clip, 0, &[], blend);
                } else {
                    let quad = TextLayerQuad { opacity: q.opacity, straight: q.straight, ..TextLayerQuad::new(qr, id, [q.width, q.height], m, clip) };
                    self.text_quad(ctx, quad);
                }
            }
        }
        Ok(())
    }
    /// The node's Inset UIShadows: over its fill, image and text (a CanvasGroup's: over its composite, not
    /// faded by it), under its strokes and children (fixtures/shadow-probe-inset2.luau)
    pub(crate) fn group_inset_shadows(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
    ) -> Result<(), DrawError> {
        if !array(&node["shadows"]).iter().any(inset_shadow) {
            return Ok(());
        }
        let start = Instant::now();
        let _scope = crate::microprofile::scope("Shadows");
        let result = self.group_shadows_inner(ctx, node, true);
        self.stats.shadows_ms += start.elapsed().as_secs_f64() * 1000.;
        result
    }
    fn group_shadows_inner(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
        inset: bool,
    ) -> Result<(), DrawError> {
        let moved = super::images::translated_image_node(node);
        let radii = radius(&node["corner"], self.scale);
        // UIShadows draw below the element, Inset ones over its fill, image and text; without ShowBehindParent the frame's
        // shape is cut out. Mode = Text draws nothing here: it is the glow of a text object's glyphs, and nothing on any
        // other object.
        let node_id = node["id"].as_u64().unwrap_or(0);
        for (index, shadow) in shadows_in_order(node) {
            let alpha = 1. - number(&shadow["transparency"], 0.);
            if alpha <= 0. || shadow["mode"] == "Text" || inset_shadow(shadow) != inset {
                continue;
            }
            let blur = number(&shadow["blur"], 0.).max(0.) * self.scale;
            // (a turn that an ancestor's cancels: without blur on snapped edges, like the node's fill)
            let node = moved.as_ref().filter(|_| blur <= 0.).unwrap_or(node);
            let p = physical_rect(node, self.scale);
            let r = p.rect;
            let m = node_transform(node, ctx.origin, self.scale);
            if inset || shadow["behind"] == false {
                self.cut_shadow(ctx, node, shadow, p, m, radii, alpha, inset, true);
                continue;
            }
            // The shadow's box: the snapped element rect grown by Spread (the total per axis, not per side) and
            // moved by Offset; corner radii above 0 grow by half the smaller spread
            let sx = component(&shadow["spread"], 0, 0.) * self.scale;
            let sy = component(&shadow["spread"], 1, 0.) * self.scale;
            let w = r.w + sx;
            let h = r.h + sy;
            if w <= 0. || h <= 0. {
                continue;
            }
            let cx = r.x + r.w / 2. + component(&shadow["offset"], 0, 0.) * self.scale;
            let cy = r.y + r.h / 2. + component(&shadow["offset"], 1, 0.) * self.scale;
            let frame_radii = radii;
            let radii = radii.map(|v| {
                if v > 0. {
                    (v + sx.min(sy) / 2.).max(0.)
                } else {
                    0.
                }
            });
            // A turned shadow without blur has a hard edge on the screen (data/studio/shadow-turned.json)
            if blur <= 0. && !p.snapped {
                let [r, g, b] = color(&shadow["color"], [0.; 3]).map(stop_byte);
                let mut fill = [r, g, b, super::shadows::shadow_byte(1., alpha)];
                premultiply(&mut fill);
                if !self.outline_shadow(ctx, [cx, cy], [w / 2., h / 2.], radii, m, clip_rect(node, ctx.origin, self.scale), fill) {
                    self.cut_shadow(ctx, node, shadow, p, m, frame_radii, alpha, inset, false);
                }
                continue;
            }
            let pad = super::shadows::shadow_reach(blur);
            let x = (cx - w / 2. - pad).floor();
            let y = (cy - h / 2. - pad).floor();
            let width = ((cx + w / 2. + pad).ceil() - x) as u32;
            let height = ((cy + h / 2. + pad).ceil() - y) as u32;
            let clip = clip_rect(node, ctx.origin, self.scale);
            let translation = m[0] == 1. && m[1] == 0. && m[2] == 0. && m[3] == 1.;
            // Wider or taller than a texture can be: the layer holds the part that shows (each of its pixels is computed
            // from where it lies), a turned one's in the target's pixels
            let over = over_texture_limit(Rect::new(x, y, width as f64, height as f64));
            if over && !translation {
                self.cut_shadow(ctx, node, shadow, p, m, frame_radii, alpha, inset, false);
                continue;
            }
            let (x, y, width, height) = if over {
                let shown = visible_part(ctx, Rect::new(x, y, width as f64, height as f64), [m[4], m[5]], clip);
                if shown.w <= 0. || shown.h <= 0. {
                    continue;
                }
                (shown.x, shown.y, shown.w as u32, shown.h as u32)
            } else {
                (x, y, width, height)
            };
            let rgb = color(&shadow["color"], [0.; 3]).map(stop_byte);
            // lx = (x + px + 0.5) - cx is exact when cx is on a 1/1024 grid (every operand a small
            // multiple of 2^-10), and then equals (px + 0.5) - (cx - x): the layer is keyed and
            // rasterized relative to (x, y) and reused wherever the shadow moves by whole pixels
            let dyadic = |v: f64| (v * 1024.).fract() == 0. && v.abs() < 1e9;
            let (ox, oy) = if dyadic(cx) && dyadic(cy) { (x, y) } else { (0., 0.) };
            let (x, y, cx, cy) = (x - ox, y - oy, cx - ox, cy - oy);
            let scale = self.scale;
            let geometry =
                super::keys::to_string(&(x, y, cx, cy, width, height, w, h, blur, radii, alpha, scale)).unwrap_or_default();
            let key = format!("shadow:{}", super::keys::to_string(&(&geometry, rgb)).unwrap_or_default());
            let (x, y) = (x + ox, y + oy);
            let (lx0, ly0) = (x - ox, y - oy);
            // The alpha depends on the geometry alone, the colour is copied in: a recoloured shadow (a tween)
            // is tinted from its kept alpha, and its straight and premultiplied layers share one
            let alpha = move || shadow_alpha_bytes([lx0, ly0], [cx, cy], [width, height], [w, h], blur, radii, alpha, scale);
            let kept = match self.shadow_alpha.get_mut(&geometry) {
                Some((cached, used)) => {
                    *used = self.frame;
                    let slot = std::sync::OnceLock::new();
                    let _ = slot.set(cached.clone());
                    std::sync::Arc::new(slot)
                }
                None => {
                    let slot = std::sync::Arc::new(std::sync::OnceLock::new());
                    self.pending_shadow_alpha.push((geometry, slot.clone()));
                    slot
                }
            };
            let raster_for = move |straight: bool| {
                let kept = kept.clone();
                move || {
                    // (made without the raster pool: raster_ahead.rs's rule for a value that jobs wait for)
                    let alpha = kept.get_or_init(|| std::sync::Arc::new(alpha()));
                    // Each alpha byte's pixel (the colour, premultiplied unless straight), looked up
                    let mut table = [[0u8; 4]; 256];
                    for (a, pixel) in table.iter_mut().enumerate() {
                        *pixel = [rgb[0], rgb[1], rgb[2], a as u8];
                        if !straight {
                            premultiply(pixel);
                        }
                    }
                    alpha.iter().flat_map(|a| table[*a as usize]).collect()
                }
            };
            let rect = Rect::new(x, y, width as f64, height as f64);
            // The part in the shadow's exact box (exact_shadow_boxes: where three halos overlap, shadow-probe-p)
            // blends like an image (straight bytes, BlendMode::Image), the rest premultiplied; one draw per clip rect
            let exact = (translation && ctx.target == FRAME_TARGET)
                .then(|| self.exact_shadows.get(&(node_id, index)).copied())
                .flatten();
            if let Some(exact) = exact {
                let l = rect.translated(m[4], m[5]);
                let l = [l.x, l.y, l.x + l.w, l.y + l.h];
                let e = [l[0].max(exact[0]), l[1].max(exact[1]), l[2].min(exact[2]), l[3].min(exact[3])];
                if e[0] < e[2] && e[1] < e[3] {
                    let straight_key = format!("straight-{key}");
                    let straight_raster = raster_for(true);
                    let (.., straight_id) = self.cached_layer(straight_key, x as i32, y as i32, width, height, Box::new(straight_raster));
                    let (.., id) = self.cached_layer(key, x as i32, y as i32, width, height, Box::new(raster_for(false)));
                    let c = clip.unwrap_or(NO_CLIP);
                    let parts = [
                        (e, true),
                        ([l[0], l[1], l[2], e[1]], false),
                        ([l[0], e[3], l[2], l[3]], false),
                        ([l[0], e[1], e[0], e[3]], false),
                        ([e[2], e[1], l[2], e[3]], false),
                    ];
                    let target = rect.translated(m[4], m[5]);
                    for (b, straight) in parts {
                        let part = [b[0].max(c[0]), b[1].max(c[1]), b[2].min(c[2]), b[3].min(c[3])];
                        if part[0] < part[2] && part[1] < part[3] {
                            if straight {
                                self.image_layer(ctx, target, straight_id, Some(part));
                            } else {
                                self.layer(ctx, target, id, Some(part), 0, &[]);
                            }
                        }
                    }
                    continue;
                }
            }
            let (.., id) = self.cached_layer(key, x as i32, y as i32, width, height, Box::new(raster_for(false)));
            if translation {
                self.layer(ctx, rect.translated(m[4], m[5]), id, clip, 0, &[]);
            } else {
                self.text_quad(ctx, TextLayerQuad::new(rect, id, [width, height], m, clip));
            }
        }
        Ok(())
    }
    /// A turned shadow without blur, `fill` (premultiplied) in every pixel whose centre lies in the shape of half size `half`
    /// about `centre`: the shader decides that on the shape's corners as the rasterizer holds them, so a shadow that turns,
    /// moves or changes its size makes no layer. False, and nothing drawn, for one that reaches too far for the shader's
    /// numbers.
    #[allow(clippy::too_many_arguments)]
    fn outline_shadow(
        &mut self,
        ctx: &mut BuildContext,
        centre: [f64; 2],
        half: [f64; 2],
        radii: [f64; 4],
        m: Transform,
        clip: Option<[f64; 4]>,
        fill: [u8; 4],
    ) -> bool {
        // (the translation's whole part apart, as cut_shadow has it: a shadow that moves by whole pixels keeps its shape)
        let shift = [m[4].floor(), m[5].floor()];
        let about = [m[0], m[1], m[2], m[3], m[4] - shift[0], m[5] - shift[1]];
        let mut corners: Vec<[f64; 2]> = super::shadows::bare_outline(half, radii, self.scale)
            .into_iter()
            .map(|p| apply(about, centre[0] + p[0], centre[1] + p[1]))
            .map(|p| [0, 1].map(|i| (p[i] * 256. + 0.5).floor() + shift[i] * 256.))
            .collect();
        if !corners.iter().flatten().all(|v| v.abs() <= 8_000_000.) {
            return false;
        }
        let Some(&first) = corners.first() else { return true };
        let edges = corners.len();
        corners.push(first);
        let r = Rect::new(centre[0] - half[0], centre[1] - half[1], 2. * half[0], 2. * half[1]);
        let bounds = transformed_bounds(m, r, 2.);
        let start = self.begin(bounds, clip, 3);
        for t in local_texels(invert(m), [bounds[0], bounds[1]], centre) {
            self.push(t)
        }
        // Flag 64: the texels after the paint hold the outline (uber.frag.glsl inOutline)
        self.push([half[0], half[1], 0., 64.]);
        let radius = radii.iter().fold(0., |a: f64, r| a.max(*r)).min(half[0]).min(half[1]);
        let at = self.packet.texels.len();
        self.push([0., edges as f64, radius, 0.]);
        self.push([0.; 4]);
        self.push([0.; 4]);
        self.solid(fill.map(f32::from));
        self.packet.texels[at][0] = (self.packet.texels.len() - start) as f32;
        for two in corners.chunks(2) {
            let (a, b) = (two[0], two.get(1).copied().unwrap_or_default());
            self.push([a[0], a[1], b[0], b[1]]);
        }
        self.emit(ctx, start, DrawBatch::default());
        true
    }
    /// A UIShadow rasterized in device space through the node's transform, as the frame's shape cuts it (`cut`; else whole):
    /// - Inset: what the shadow of the hole leaves, inside the frame only. The hole is the frame shrunk by Spread (the
    ///   total per axis) and moved by Offset; its corner radii above 0 shrink by half the smaller spread.
    /// - ShowBehindParent = false: the outer shadow, outside the frame only.
    ///
    /// The frame cuts with its own corner edge (edges.rs corner_edge): a pixel is the shadow times the frame's
    /// coverage, or times what that leaves. A turned frame's Inset shadow without blur ends at the frame's box, which its corner
    /// edge would go past (data/studio/shadow-turned.json); a blurred one does go past it
    /// (fixtures/shadow-probe-inset2.luau).
    #[allow(clippy::too_many_arguments)]
    fn cut_shadow(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
        shadow: &Value,
        p: PhysicalRect,
        m: Transform,
        radii: [f64; 4],
        alpha: f64,
        inset: bool,
        cut: bool,
    ) {
        let frame = p.rect;
        let scale = self.scale;
        let blur = number(&shadow["blur"], 0.).max(0.) * scale;
        let sx = component(&shadow["spread"], 0, 0.) * scale;
        let sy = component(&shadow["spread"], 1, 0.) * scale;
        // The shadow's shape: the hole of an inner shadow, the grown frame of an outer one
        let (w, h) = if inset { (frame.w - sx, frame.h - sy) } else { (frame.w + sx, frame.h + sy) };
        // Without one nothing is drawn, but for an inner shadow without blur: it fills the frame
        if (w <= 0. || h <= 0.) && !(inset && blur <= 0.) {
            return;
        }
        let grow = if inset { -sx.min(sy) / 2. } else { sx.min(sy) / 2. };
        let shape_radii = radii.map(|v| if v > 0. { (v + grow).max(0.) } else { 0. });
        let cx = frame.x + frame.w / 2. + component(&shadow["offset"], 0, 0.) * scale;
        let cy = frame.y + frame.h / 2. + component(&shadow["offset"], 1, 0.) * scale;
        // What is drawn, in the node's space: the frame and a pixel around it, or the shadow's reach
        let pad = super::shadows::shadow_reach(blur);
        let local = if inset {
            Rect::new(frame.x, frame.y, frame.w, frame.h)
        } else {
            Rect::new(cx - w / 2. - pad, cy - h / 2. - pad, w + 2. * pad, h + 2. * pad)
        };
        // The layer is placed and rasterized in whole device pixels of the target; the translation's whole
        // part is left out of what it shows, so a shadow that moves by whole pixels keeps its layer
        let shift = [m[4].floor(), m[5].floor()];
        let about = [m[0], m[1], m[2], m[3], m[4] - shift[0], m[5] - shift[1]];
        let e = transformed_extent(about, local);
        let (x, y) = ((e[0] - 1.).floor(), (e[1] - 1.).floor());
        let whole = Rect::new(x, y, (e[2] + 1.).ceil() - x, (e[3] + 1.).ceil() - y);
        // Wider or taller than a texture can be, or turned and larger than the target: the layer holds the part that shows,
        // each of its pixels computed from where it lies. (The box of a long thin shadow is mostly empty, and a turned one's
        // layer is made anew when it turns or moves)
        let large = over_texture_limit(whole) || !p.snapped && whole.w * whole.h > ctx.width as f64 * ctx.height as f64;
        let layer = if large { visible_part(ctx, whole, shift, clip_rect(node, ctx.origin, scale)) } else { whole };
        let (x, y, width, height) = (layer.x, layer.y, layer.w as u32, layer.h as u32);
        if width == 0 || height == 0 || width > 16384 || height > 16384 {
            return;
        }
        let limit = (p.raw.w / 2.).min(p.raw.h / 2.);
        let rgb = color(&shadow["color"], [0.; 3]).map(stop_byte);
        let dyadic = |v: f64| (v * 1024.).fract() == 0. && v.abs() < 1e9;
        let translation = about[..4] == [1., 0., 0., 1.];
        // (an unturned shadow is keyed about its layer's corner, as the outer shadows are)
        let (ox, oy) = if translation && [cx, cy, frame.x, frame.y].into_iter().all(dyadic) { (x, y) } else { (0., 0.) };
        // Turned and without blur, the shape and the frame's box as the rasterizer holds them, about the layer's corner: a
        // pixel whose centre lies in one is in it
        let hard = (blur <= 0. && !p.snapped).then(|| {
            let on_grid = |[cx, cy]: [f64; 2], outline: Vec<[f64; 2]>| -> Vec<[i64; 2]> {
                outline.iter().map(|p| apply(about, cx + p[0], cy + p[1])).map(|p| [grid_place(p[0] - x), grid_place(p[1] - y)]).collect()
            };
            let half = [frame.w / 2., frame.h / 2.];
            let shape = super::shadows::bare_outline([w / 2., h / 2.], shape_radii, scale);
            (on_grid([cx, cy], shape), on_grid([frame.x + half[0], frame.y + half[1]], super::shadows::bare_outline(half, [0.; 4], scale)))
        });
        let key = format!(
            "cut-shadow:{}",
            super::keys::to_string(&(
                (x - ox, y - oy, cx - ox, cy - oy, frame.x - ox, frame.y - oy, frame.w, frame.h),
                (width, height, w, h, blur, radii, shape_radii, limit),
                (alpha, inset, cut, p.snapped, rgb, about, scale)
            ))
            .unwrap_or_default()
        );
        let raster = move || {
            let (x, y, cx, cy) = (x - ox, y - oy, cx - ox, cy - oy);
            let half = [frame.w / 2., frame.h / 2.];
            let (fx, fy) = (frame.x - ox + half[0], frame.y - oy + half[1]);
            let to_local = invert(about);
            let radii = radii.map(|r| r.max(0.).min(limit));
            let mut bytes = vec![0; (width * height) as usize * 4];
            for (py, row) in bytes.chunks_exact_mut(width as usize * 4).enumerate() {
                let within = |outline: &[[i64; 2]]| {
                    let span = grid_span(outline, py as i64);
                    span.start.clamp(0, width as i64) as usize..span.end.clamp(0, width as i64) as usize
                };
                let spans = hard.as_ref().map(|(shape, frame)| (within(shape), within(frame)));
                let painted = match &spans {
                    Some((_, frame)) if inset => frame.clone(),
                    Some((shape, _)) => shape.clone(),
                    None => 0..width as usize,
                };
                for px in painted {
                    let [lx, ly] = apply(to_local, x + ox + px as f64 + 0.5, y + oy + py as f64 + 0.5);
                    let p = [lx - ox - fx, ly - oy - fy];
                    let coverage = || {
                        super::edges::corner_edge(
                            super::edges::rounded_box_distance(p, half, radii),
                            super::edges::box_slope(p, half, radii, [to_local[0], to_local[1]], [to_local[2], to_local[3]], 1.0),
                        )
                    };
                    let keep = match (inset, cut) {
                        (true, _) => coverage(),
                        (false, true) => 1. - coverage(),
                        (false, false) => 1.,
                    };
                    if keep <= 0. {
                        continue;
                    }
                    let share = match &spans {
                        Some((shape, _)) => f64::from(!inset || !shape.contains(&px)),
                        None => {
                            let share = if inset { super::shadows::hole_share } else { super::shadows::shadow_share };
                            share([lx - ox - cx, ly - oy - cy], [w / 2., h / 2.], shape_radii, blur, scale)
                        }
                    };
                    let a = super::shadows::shadow_byte(share * keep, alpha);
                    if a > 0 {
                        row[px * 4..px * 4 + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], a]);
                    }
                }
            }
            premultiply(&mut bytes);
            bytes
        };
        let rect = Rect::new(x + shift[0], y + shift[1], width as f64, height as f64);
        let clip = clip_rect(node, ctx.origin, scale);
        let (.., id) = self.cached_layer(key, x as i32, y as i32, width, height, Box::new(raster));
        self.layer(ctx, rect, id, clip, 0, &[]);
    }
    pub(crate) fn group_strokes(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
    ) -> Result<(), DrawError> {
        let start = Instant::now();
        let _scope = crate::microprofile::scope("Strokes");
        self.stats.strokes += array(&node["strokes"])
            .iter()
            .filter(|s| s["mode"] != "Contextual" || !node["text"].is_object())
            .count() as u64;
        let result = self.group_strokes_inner(ctx, node, None);
        self.stats.strokes_ms += start.elapsed().as_secs_f64() * 1000.;
        result
    }
    /// A node's border strokes drawn through `transform` (the screen -> texture
    /// scale of a resampled CanvasGroup) into its texture, under `clip` (whole texels).
    pub(crate) fn texture_strokes(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
        transform: Transform,
        clip: Option<[f64; 4]>,
    ) -> Result<(), DrawError> {
        let start = Instant::now();
        let _scope = crate::microprofile::scope("Strokes (group texture)");
        self.stats.strokes += array(&node["strokes"])
            .iter()
            .filter(|s| s["mode"] != "Contextual" || !node["text"].is_object())
            .count() as u64;
        let result = self.group_strokes_inner(ctx, node, Some((transform, clip)));
        self.stats.strokes_ms += start.elapsed().as_secs_f64() * 1000.;
        result
    }
    fn group_strokes_inner(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
        space: Option<(Transform, Option<[f64; 4]>)>,
    ) -> Result<(), DrawError> {
        let node_clip = match space {
            Some((_, clip)) => clip,
            None => clip_rect(node, ctx.origin, self.scale),
        };
        for stroke in array(&node["strokes"]) {
            if stroke["mode"] == "Contextual" && node["text"].is_object() {
                continue;
            }
            let alpha = 1. - number(&stroke["transparency"], 0.);
            // Device px in float32, as Studio multiplies
            let thickness = (number(&stroke["thickness"], 0.) as f32 * self.scale as f32) as f64;
            if alpha <= 0. || thickness <= 0. {
                continue;
            }
            let physical = physical_rect(node, self.scale);
            let mut rect = physical.rect;
            // Corner radii clamp to half the unsnapped short side
            let mut limit = if physical.snapped {
                Some(physical.raw.w.min(physical.raw.h) / 2.)
            } else {
                None
            };
            let super::coverage::PlacedStroke { grow, radii, outward, joins, bars } = super::coverage::place_stroke(
                radius(&node["corner"], self.scale),
                stroke["position"].as_str().unwrap_or("Outer"),
                stroke["joins"].as_str().unwrap_or("Round"),
                thickness,
                number(&stroke["borderOffset"], 0.) * self.scale,
            );
            if grow != 0. {
                rect = Rect::new(rect.x - grow, rect.y - grow, rect.w + 2. * grow, rect.h + 2. * grow);
                limit = limit.map(|v| (v + grow).max(0.));
            }
            // (an object without a width or a height has its strokes too: data/studio/stroke-empty.json; one that an offset
            // moved past the middle has none)
            if rect.w < 0. || rect.h < 0. || (grow < 0. && (rect.w == 0. || rect.h == 0.)) {
                continue;
            }
            let m = match space {
                Some((transform, _)) => transform,
                None => node_transform(node, ctx.origin, self.scale),
            };
            if bars && !stroke["gradient"].is_object() {
                let paint = solid_paint(color(&stroke["color"], [1.; 3]), alpha8(alpha) as f64 / 255.);
                self.stroke_bars(ctx, rect, thickness, m, physical.snapped, node_clip, paint);
                continue;
            }
            // The stroke's device-space layer, at least 2 px past the stroke and a pixel past its margin, clamped to the canvas
            // drawn into
            let reach = outward + 1. + super::edges::stroke_margin(self.scale).ceil().max(1.);
            let extent = transformed_extent(m, Rect::new(rect.x - reach, rect.y - reach, rect.w + 2. * reach, rect.h + 2. * reach));
            let x = extent[0].floor().max(-2.);
            let y = extent[1].floor().max(-2.);
            let w = (extent[2].ceil().min(ctx.width as f64 + 2.) - x).max(0.) as u32;
            let h = (extent[3].ceil().min(ctx.height as f64 + 2.) - y).max(0.) as u32;
            if w == 0 || h == 0 {
                continue;
            }
            // The layer is drawn over this box under node_clip: nothing to draw, nothing to rasterize
            if Self::culled(ctx, [x, y, x + w as f64, y + h as f64], node_clip) {
                continue;
            }
            let rotated = m[1].abs() > 1e-9 || m[2].abs() > 1e-9;
            let rgb = color(&stroke["color"], [1.; 3]).map(quantize);
            // (a size just below 0 is one of 0 on whole pixels)
            let limit = limit.unwrap_or((rect.w / 2.).min(rect.h / 2.)).max(0.);
            // A soft outer edge can take its slope per 2 x 2 block of screen pixels: its layer then depends on which of the
            // four places in a block it starts at
            let reach = [outward, thickness - outward];
            let parity = if super::coverage::stroke_follows_blocks(radii, limit, reach, joins) {
                [x, y].map(|v| (v as i64).rem_euclid(2))
            } else {
                [0, 0]
            };
            let joins = joins.to_string();
            let gradient = stroke["gradient"].is_object().then(|| stroke["gradient"].clone());
            let scale = self.scale;
            // Under a turn, or a scale (a resampled CanvasGroup's texture), the gradient spans the stroke in the node's
            // own space and each pixel takes it where it lies there, as a turned frame's fill does
            // (fixtures/group-probe-stroke-gradient.luau)
            let own_space = rotated || m[0] != 1. || m[3] != 1.;
            let shift = if own_space { [0., 0.] } else { [m[4], m[5]] };
            let mesh = gradient.as_ref().map(|gradient| {
                let outer = [
                    rect.x - outward + shift[0],
                    rect.y - outward + shift[1],
                    rect.x + rect.w + outward + shift[0],
                    rect.y + rect.h + outward + shift[1],
                ];
                super::gradients::gradient_mesh(
                    gradient,
                    [outer[0], outer[1], outer[2] - outer[0], outer[3] - outer[1]],
                    rgb.map(|v| v as f64),
                    alpha8(alpha) as f64,
                    [outer[0] - 2., outer[1] - 2., outer[2] + 2., outer[3] + 2.],
                )
            });
            // Under a translation with every coordinate on a 1/1024 grid (snapped rects, the usual stroke
            // widths), border_stroke_alpha computes exact differences of pixel centres and edges, so its
            // coverage depends on the rect relative to the layer, not on where the layer is: a scrolled stroke is rasterized once, not at every offset.
            // A gradient adds its mesh relative to the layer (GradientMesh::local).
            let dyadic = |v: f64| (v * 1024.).fract() == 0. && v.abs() < 1e9;
            let relative = m[0] == 1.
                && m[1] == 0.
                && m[2] == 0.
                && m[3] == 1.
                && !rotated
                && [rect.x, rect.y, rect.w, rect.h, m[4], m[5], thickness, outward, x, y]
                    .into_iter()
                    .all(dyadic);
            let local_mesh = match &mesh {
                Some(mesh) if relative => mesh.local([x, y]).map(Some),
                Some(_) => None,
                None => Some(None),
            };
            // The pixels depend on the transparency through its vertex alpha byte only
            let a8 = alpha8(alpha);
            let key = if let (true, Some(local_mesh)) = (relative, &local_mesh) {
                format!(
                    "stroke-local:{}",
                    super::keys::to_string(&(
                        [rect.x + m[4] - x, rect.y + m[5] - y, rect.w, rect.h],
                        radii,
                        limit,
                        thickness,
                        &joins,
                        [w, h],
                        scale,
                        outward,
                        rgb,
                        a8,
                        local_mesh,
                        parity
                    ))
                    .unwrap_or_default()
                )
            } else {
                format!(
                "stroke:{}",
                super::keys::to_string(&(
                    [rect.x, rect.y, rect.w, rect.h],
                    radii,
                    limit,
                    thickness,
                    &joins,
                    [x, y],
                    [w, h],
                    m,
                    rotated,
                    scale,
                    outward,
                    rgb,
                    a8,
                    &gradient
                ))
                .unwrap_or_default()
                )
            };
            let coverage = {
                let joins = joins.clone();
                move || StrokeCoverage {
                    coverage: super::coverage::border_stroke_alpha(
                        rect,
                        radii,
                        limit,
                        thickness,
                        outward,
                        &joins,
                        [x as i32, y as i32],
                        [w, h],
                        invert(m),
                        scale,
                    ),
                }
            };
            let coverage_key = if relative {
                format!(
                    "local:{}",
                    super::keys::to_string(&(
                        [rect.x + m[4] - x, rect.y + m[5] - y, rect.w, rect.h],
                        radii,
                        limit,
                        thickness,
                        &joins,
                        [w, h],
                        scale,
                        outward,
                        parity
                    ))
                    .unwrap_or_default()
                )
            } else {
                format!(
                    "absolute:{}",
                    super::keys::to_string(&(
                        [rect.x, rect.y, rect.w, rect.h],
                        radii,
                        limit,
                        thickness,
                        &joins,
                        [x, y],
                        [w, h],
                        m,
                        rotated,
                        scale,
                        outward
                    ))
                    .unwrap_or_default()
                )
            };
            let Some(mesh) = mesh else {
                // Without a gradient the layer is its coverage tinted with the colour and alpha byte: the
                // coverage is kept by the geometry (relative to the layer like the key), so a stroke whose
                // transparency or colour animates is tinted, not rasterized again. Its small tinted layers
                // are cached on probation (one-off tween steps must not push reused layers out).
                let raster: Box<dyn FnOnce() -> Vec<u8> + Send> = match self.stroke_coverage.get_mut(&coverage_key) {
                    Some((cached, used)) => {
                        *used = self.frame;
                        let cached = cached.clone();
                        Box::new(move || {
                            let bytes = tint_stroke(&cached, rgb, a8);
                            // R_INTERFACE_VERIFY_LAYER_CACHE=1: the coverage kept is the coverage computed here
                            verify_layer_hit(&format!("stroke coverage {coverage_key}"), &bytes, Box::new(move || tint_stroke(&coverage(), rgb, a8)));
                            bytes
                        })
                    }
                    None => {
                        let slot = std::sync::Arc::new(std::sync::OnceLock::new());
                        self.pending_coverage.push((coverage_key, slot.clone()));
                        Box::new(move || {
                            let computed = std::sync::Arc::new(coverage());
                            let bytes = tint_stroke(&computed, rgb, a8);
                            let _ = slot.set(computed);
                            bytes
                        })
                    }
                };
                let probation = u64::from(w) * u64::from(h) <= 65536;
                let (.., id) = self.cached_layer_with(key, x as i32, y as i32, w, h, raster, probation);
                self.layer(ctx, Rect::new(x, y, w as f64, h as f64), id, node_clip, 0, &[]);
                continue;
            };
            // With one, the kept coverage too (the gradient animates: a rotating stroke's every frame is new),
            // shaded with the field where there is coverage (elsewhere the alpha byte is 0 whatever the field)
            let kept = match self.stroke_coverage.get_mut(&coverage_key) {
                Some((cached, used)) => {
                    *used = self.frame;
                    Ok(cached.clone())
                }
                None => {
                    let slot = std::sync::Arc::new(std::sync::OnceLock::new());
                    self.pending_coverage.push((coverage_key, slot.clone()));
                    Err(slot)
                }
            };
            let raster = move || {
                let computed = match kept {
                    Ok(cached) => cached,
                    Err(slot) => {
                        let computed = std::sync::Arc::new(coverage());
                        let _ = slot.set(computed.clone());
                        computed
                    }
                };
                let StrokeCoverage { coverage } = &*computed;
                // A horizontal or vertical gradient: its repeated rows or periods (GradientMesh::field_by_rows) shade the
                // covered pixels
                if !own_space
                    && stroke_bands_enabled()
                    && let Some(rows) = mesh.field_by_rows([x, y, x + w as f64, y + h as f64])
                {
                    return stroke_strip_pixels(coverage, &rows, w as usize);
                }
                let field = if own_space {
                    // (dithered by the pixel of the target it is drawn into)
                    let to_node = invert(m);
                    let mut field = vec![0.; w as usize * h as usize * 4];
                    for (k, texel) in field.chunks_exact_mut(4).enumerate() {
                        if coverage[k] > 0. {
                            let (tx, ty) = (x + (k % w as usize) as f64, y + (k / w as usize) as f64);
                            texel.copy_from_slice(&mesh.at_turned(apply(to_node, tx + 0.5, ty + 0.5), tx as i64, ty as i64));
                        }
                    }
                    field
                } else {
                    mesh.field_where([x, y, x + w as f64, y + h as f64], |k| coverage[k] > 0.)
                };
                let mut bytes = vec![0; w as usize * h as usize * 4];
                // The pixels from `first` on. One without coverage has the alpha byte 0: transparent black, left zero
                let shade = |first: usize, bytes: &mut [u8]| {
                    for k in covered(&coverage[first..first + bytes.len() / 4]) {
                        let (field, p) = (&field[(first + k) * 4..][..4], &mut bytes[k * 4..k * 4 + 4]);
                        // coverage::stroke_alpha_byte: the gradient's interpolated vertex alpha times coverage
                        p[3] = super::coverage::stroke_alpha_byte(coverage[first + k] as f64, field[3] as f64);
                        for c in 0..3 {
                            p[c] = mul_div255(gpu8(field[c] as f64 / 255.), p[3]);
                        }
                    }
                };
                if super::sampling::parallel_rows(w as usize * h as usize) {
                    use rayon::prelude::*;
                    let band = super::sampling::PARALLEL_PIXELS;
                    bytes.par_chunks_mut(band * 4).enumerate().for_each(|(n, bytes)| shade(n * band, bytes));
                } else {
                    shade(0, &mut bytes);
                }
                bytes
            };
            // On probation: shading the kept coverage again is cheap, and an animated gradient's layers are one-offs
            let (.., id) = self.cached_layer_with(key, x as i32, y as i32, w, h, Box::new(raster), true);
            self.layer(
                ctx,
                Rect::new(x, y, w as f64, h as f64),
                id,
                node_clip,
                0,
                &[],
            );
        }
        Ok(())
    }
    pub(crate) fn draw_post(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
        assets: &AssetStore,
    ) -> Result<(), DrawError> {
        let start = Instant::now();
        let _scope = crate::microprofile::scope("Post (text / images over)");
        if node["scroll"].is_object() {
            self.stats.scrollbars += 1;
        }
        let result = self.draw_post_inner(ctx, node, assets);
        self.stats.scrollbars_ms += start.elapsed().as_secs_f64() * 1000.;
        result
    }
    fn draw_post_inner(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
        assets: &AssetStore,
    ) -> Result<(), DrawError> {
        let scroll = &node["scroll"];
        if !scroll.is_object() {
            return Ok(());
        }
        // A touch device's bars (`touch`, their strength; engine/input/touch.rs): none at 0, else the bars' alpha times it
        // (the border line beside them at full strength while they show; measured P6e)
        let touch = scroll["touch"].as_f64();
        if touch.is_some_and(|strength| strength <= 0.) {
            return Ok(());
        }
        let t = (number(&scroll["thickness"], 0.) - 1e-6).ceil();
        let [fx, fy, fw, fh] = std::array::from_fn(|i| component(&node["rect"], i, 0.));
        // A frame too small for its bars draws them faded, by its longer side (scroll_bar_opacity); faded out, it draws
        // neither the bars nor the border line beside them
        let fade = scroll_bar_opacity(fw.max(fh), t);
        if fade <= 0. {
            return Ok(());
        }
        let transparency = 1. - (1. - number(&scroll["transparency"], 0.)) * touch.unwrap_or(1.) * fade;
        if t <= 0. || alpha8(1. - transparency) == 0 {
            return Ok(());
        }
        // The frame's border also runs between the window and each bar: a line BorderSizePixel thick in the
        // border's colour along the window's edge, across the whole frame (the window is that much smaller:
        // AbsoluteWindowSize is the frame less the bar and the border). Measured, Studio 0.747
        // (fixtures/layout-probe-scrollgap.luau: thickness 4 to 13, borders of 0, 1 and 3, a bar on the left,
        // one bar or both): none without a border.
        let border = number(&node["border"]["size"], 0.);
        let window: Option<[f64; 4]> = scroll["window"].is_array().then(|| std::array::from_fn(|i| component(&scroll["window"], i, 0.)));
        if let (true, Some([wx, wy, ww, wh]), true) = (border > 0., window, node["matrix"].is_null()) {
            let alpha = alpha8(1. - number(&node["bg"]["transparency"], 0.));
            let paint = solid_paint(color(&node["border"]["color"], [0.; 3]), alpha as f64 / 255.);
            let mut lines: Vec<[f64; 4]> = Vec::new();
            if scroll["vertical"] == true {
                let x = if scroll["verticalPosition"] == "Left" { wx - border } else { wx + ww };
                lines.push([x, fy, border, fh]);
            }
            if scroll["horizontal"] == true {
                lines.push([fx, wy + wh, fw, border]);
            }
            for rect in lines {
                let mut part = serde_json::json!({ "rect": rect });
                part["clip"] = node["clip"].clone();
                let p = physical_rect(&part, self.scale);
                let m = node_transform(&part, ctx.origin, self.scale);
                if alpha > 0 && p.snapped {
                    self.rect(ctx, p.rect.translated(m[4], m[5]), clip_rect(&part, ctx.origin, self.scale), paint, None);
                }
            }
        }
        for horizontal in [false, true] {
            if scroll[if horizontal { "horizontal" } else { "vertical" }] != true {
                continue;
            }
            let other = scroll[if horizontal { "vertical" } else { "horizontal" }] == true;
            let axis = if horizontal { 0 } else { 1 };
            // The thumb runs over the window's length (the frame less the other bar and the border beside it:
            // a bordered frame's thumb is that much shorter; the same probe)
            let visible = match window {
                Some(window) => window[axis + 2],
                None => (if horizontal { fw } else { fh }) - if other { t } else { 0. },
            };
            let canvas = component(&scroll["canvas"], axis + 2, 0.);
            // The thumb's length and its way along the window come from the lengths a script reads (`read`, engine/export.rs):
            // AbsoluteWindowSize and AbsoluteCanvasSize, which float32 leaves a little off at some places, so that a thumb of
            // 22.5 px is 22 or 23 long and one of 23 at the canvas's end stops a pixel short. Measured in Studio 0.751 at 1.5x
            // on vertical bars (recordings ui-draw/scroll-thumb-ties, -2 and -3): 1,920 of 1,920
            let [visible_read, canvas_read] = [(axis, visible), (axis + 2, canvas)].map(|(index, own)| component(&scroll["read"], index, own));
            // Measured, whole logical px: thumb = max(2t + 1, round(visible^2 / canvas)), offset
            // floor((visible - thumb) * CanvasPosition / (canvas - visible)) (fixtures/image-probe-scroll.luau:
            // e.g. 350 / 449 -> 273); a clamped thumb keeps a 1 logical px middle
            // (fixtures/image-probe-scroll-min.luau; max(2t, ...) missed every clamped bar)
            let thumb = bar_thumb(visible_read, canvas_read, t, horizontal);
            let range = canvas - visible;
            let pos = component(
                &scroll["canvasPosition"],
                axis,
                component(&scroll["window"], axis, 0.) - component(&scroll["canvas"], axis, 0.),
            );
            let thumb = if touch.is_some() { touch_thumb(thumb, t, visible, pos, range) } else { thumb };
            let progress = if range > 0. {
                (pos / range).clamp(0., 1.)
            } else {
                0.
            };
            let offset = ((visible_read - thumb).max(0.) * progress).floor();
            let x = if horizontal {
                fx + offset
            } else if scroll["verticalPosition"] == "Left" {
                fx
            } else {
                fx + fw - t
            };
            let y = if horizontal { fy + fh - t } else { fy + offset };
            // The middle part is at least one GUI px, centred on the thumb: a horizontal thumb shorter than its two caps
            // (a window of 12 px for t 7) still shows a 1 px middle at its centre (fixtures/image-probe-scroll-tiny.luau,
            // a 0.747 client, at 1x, 1.5x and 2x)
            let middle = (thumb - 2. * t).max(1.);
            for (key, start, length) in [
                ("topImage", 0., t),
                ("midImage", (thumb - middle) / 2., middle),
                ("bottomImage", thumb - t, t),
            ] {
                let Some(uri) = scroll[key].as_str() else {
                    continue;
                };
                // Horizontal parts: the vertical artwork on a quad turned a quarter turn counter-clockwise
                // about its centre (artwork top -> left), drawn like a rotated ImageLabel: the unsnapped quad,
                // pixel centres on its left / top edge in and on its right / bottom edge out (ties round down: a
                // thumb ending at 499.5 device px ends at column 499; fixtures/image-probe-hscroll.luau)
                let (rect, turn) = if horizontal {
                    let (px, py, pw, ph) = (x + start, y, length, t);
                    let (cx, cy) = (px + pw / 2., py + ph / 2.);
                    (
                        [cx - ph / 2., cy - pw / 2., ph, pw],
                        Some([0., -1., 1., 0., cx - cy, cx + cy]),
                    )
                } else {
                    ([x, y + start, t, length], None)
                };
                // The @2x file of a built-in texture when it exists, at 1x DPI too (notes/images.md: the 1x
                // caps left 3-8 level differences on every thumb end)
                let hi =
                    if uri.starts_with("rbxasset://") && uri.ends_with(".png") {
                        Some(format!("{}@2x.png", &uri[..uri.len() - 4]))
                    } else {
                        None
                    };
                let (source, density) =
                    if let Some(asset) = hi.as_deref().and_then(|u| assets.image(u)) {
                        (asset, 2.)
                    } else if let Some(asset) = assets.image(uri) {
                        (asset, 1.)
                    } else {
                        continue;
                    };
                let mut part = serde_json::json!({"rect":rect,"image":{"uri":source.id.0,"density":density,"color":scroll["color"],"transparency":transparency,"scaleType":"Stretch"}});
                part["clip"] = node["clip"].clone();
                part["matrix"] = node["matrix"].clone();
                if let Some(turn) = turn {
                    let base: Transform = if node["matrix"].is_array() {
                        std::array::from_fn(|i| component(&node["matrix"], i, IDENTITY[i]))
                    } else {
                        IDENTITY
                    };
                    part["matrix"] = serde_json::json!(multiply(base, turn));
                }
                let p = physical_rect(&part, self.scale);
                let r = p.rect;
                let ir = super::images::ImageRect {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    raw: [p.raw.x, p.raw.y, p.raw.w, p.raw.h],
                    snapped: p.snapped,
                };
                if let Some(planned) = super::images::plan_image(
                    &part,
                    source,
                    ir,
                    [0.; 4],
                    node_transform(&part, ctx.origin, self.scale),
                    self.scale,
                    &mut self.image_cache,
                    super::images::image_pool_enabled(),
                ) {
                    let (layer_x, layer_y, layer_w, layer_h, id) = self.planned_image_layer(planned);
                    let (tx, ty) = if p.snapped {
                        (-ctx.origin[0], -ctx.origin[1])
                    } else {
                        (0., 0.)
                    };
                    self.image_layer(
                        ctx,
                        Rect::new(
                            layer_x as f64 + tx,
                            layer_y as f64 + ty,
                            layer_w as f64,
                            layer_h as f64,
                        ),
                        id,
                        clip_rect(&part, ctx.origin, self.scale),
                    );
                }
            }
        }
        Ok(())
    }
}

/// A text node with a glow (a UIShadow of Mode = Text that shows) and rich-text marks: the node with only its marks
/// (fills, strokes, underlines and strikethroughs clear) and the node without them, drawn under and over the glow.
/// None for any other node, which draws its marks with its glyphs.
fn marks_under_glow(node: &Value) -> Option<(Value, Value)> {
    let text = &node["text"];
    let shows = |v: &Value| number(&v["transparency"], 0.) < 1.;
    let glows = array(&node["shadows"]).iter().any(|s| s["mode"] == "Text" && shows(s));
    let marked = array(&text["runs"]).iter().any(|run| run["mark"].is_object() && shows(&run["mark"]));
    if !glows || !marked {
        return None;
    }
    let (mut marks, mut rest) = (node.clone(), node.clone());
    // (a fill's and a legacy stroke's opacity are the text's times their own; underlines and strikethroughs are
    // the fill's; a Contextual UIStroke and a run's <stroke> have their own)
    marks["text"]["transparency"] = Value::from(1.);
    marks["strokes"] = Value::Array(Vec::new());
    // (a TextBox's selection and caret are drawn once, with the text)
    if let Some(marks) = marks.as_object_mut() {
        marks.remove("selection");
        marks.remove("caret");
    }
    for run in marks["text"]["runs"].as_array_mut().into_iter().flatten() {
        if let Some(run) = run.as_object_mut() {
            run.remove("stroke");
        }
    }
    for run in rest["text"]["runs"].as_array_mut().into_iter().flatten() {
        if let Some(run) = run.as_object_mut() {
            run.remove("mark");
        }
    }
    Some((marks, rest))
}

/// Whether a layer the size of `r` would be wider or taller than a texture can be (MAX_TEXTURE_SIDE)
pub(crate) fn over_texture_limit(r: Rect) -> bool {
    r.w > MAX_TEXTURE_SIDE as f64 || r.h > MAX_TEXTURE_SIDE as f64
}

/// The whole local pixels of `r`, drawn through the translation `t`, that cover the part of the target under `clip`:
/// no larger than the target, so a layer of only these pixels fits a texture whatever the size of `r`
pub(crate) fn visible_part(ctx: &BuildContext, r: Rect, t: [f64; 2], clip: Option<[f64; 4]>) -> Rect {
    let c = clip.unwrap_or(NO_CLIP);
    let l = r.x.max((c[0].max(0.) - t[0]).floor());
    let top = r.y.max((c[1].max(0.) - t[1]).floor());
    let right = (r.x + r.w).min((c[2].min(ctx.width as f64) - t[0]).ceil());
    let bottom = (r.y + r.h).min((c[3].min(ctx.height as f64) - t[1]).ceil());
    Rect::new(l, top, (right - l).max(0.), (bottom - top).max(0.))
}

/// A solid (rounded) fill's premultiplied layer: pixels [x0, x0 + w) x [y0, y0 + h) of a `size` rect whose
/// coverage is corner_coverage_region_on_screen's (1 without radii), each pixel (colour, gpu8(a / 255 x
/// coverage)) premultiplied, `fill` being (colour, a). Coverage is exactly 1 far inside every edge
/// (corner_band_regions): those pixels are one repeated value, and the coverage is computed along the edges only.
fn solid_fill_pixels(
    size: [u32; 2],
    radii: [f64; 4],
    limit: f64,
    at: [i32; 2],
    extent: [u32; 2],
    (colour, a): ([f64; 3], u8),
    screen: [i64; 2],
) -> Vec<u8> {
    let rgb = colour.map(quantize);
    let pixel = |coverage: f64| {
        let alpha = gpu8(a as f64 / 255. * coverage);
        [mul_div255(rgb[0], alpha), mul_div255(rgb[1], alpha), mul_div255(rgb[2], alpha), alpha]
    };
    let [w, h] = extent;
    let mut bytes = pixel(1.).repeat(w as usize * h as usize);
    if !radii.iter().any(|v| *v > 0.) || w == 0 || h == 0 {
        return bytes;
    }
    let [x0, y0] = at;
    for [l, t, r, b] in corner_band_regions(size, radii, at, extent) {
        let coverage = super::coverage::corner_coverage_region_on_screen(
            size[0],
            size[1],
            radii,
            limit,
            l,
            t,
            (r - l) as u32,
            (b - t) as u32,
            super::coverage::corner_blocks_enabled().then_some(screen),
        );
        let pw = (r - l) as usize;
        for (row, line) in coverage.chunks_exact(pw).enumerate() {
            let y = (t - y0) as usize + row;
            for (column, value) in line.iter().enumerate() {
                let x = (l - x0) as usize + column;
                let k = (y * w as usize + x) * 4;
                bytes[k..k + 4].copy_from_slice(&pixel(*value));
            }
        }
    }
    bytes
}

/// corner_coverage_region_on_screen over a fill's crop (`extent` pixels at `at` in a `size` rect): 1 but in the corners'
/// bands (corner_band_regions), computed there alone, the same values (test fill_coverage_is_the_whole_regions).
/// R_INTERFACE_FILL_BANDS=0: the whole region.
fn fill_coverage(size: [u32; 2], radii: [f64; 4], limit: f64, at: [i32; 2], extent: [u32; 2], screen: [i64; 2]) -> Vec<f64> {
    let region = |l: i32, t: i32, w: u32, h: u32| {
        super::coverage::corner_coverage_region_on_screen(size[0], size[1], radii, limit, l, t, w, h, super::coverage::corner_blocks_enabled().then_some(screen))
    };
    let [w, h] = extent;
    if !fill_bands_enabled() {
        return region(at[0], at[1], w, h);
    }
    let mut coverage = vec![1.; w as usize * h as usize];
    for [l, t, r, b] in corner_band_regions(size, radii, at, extent) {
        let part = region(l, t, (r - l) as u32, (b - t) as u32);
        let (x, pw) = ((l - at[0]) as usize, (r - l) as usize);
        for (row, values) in part.chunks_exact(pw).enumerate() {
            let k = ((t - at[1]) as usize + row) * w as usize + x;
            coverage[k..k + pw].copy_from_slice(values);
        }
    }
    coverage
}

/// The place of a layer without text in DrawStats::raster_counts, by its image cache key (None: a layer it doesn't hold)
fn raster_slot(key: Option<&str>) -> usize {
    match key.map(|key| key.split(':').next().unwrap_or("")) {
        Some(kind) if kind.starts_with("stroke") => 1,
        Some(kind) if kind.starts_with("fill") => 2,
        Some(kind) if kind.contains("shadow") => 3,
        Some(_) => 4,
        None => 5,
    }
}

/// What a queued layer is, for the microprofiler
fn raster_kind(p: &PendingRaster) -> &'static str {
    if p.text.is_some() {
        return "Raster text";
    }
    match p.image.as_ref().map(|image| image.0.split(':').next().unwrap_or("")) {
        Some("texture") => "Raster group image",
        Some("shadow") => "Raster shadow",
        Some("stroke") | Some("stroke-local") => "Raster stroke",
        Some("fill") | Some("fill-local") | Some("fill-straight") | Some("fill-straight-local") => "Raster fill",
        Some("gradborder-straight") | Some("gradborder-local") => "Raster gradient border",
        _ => "Raster layer",
    }
}

/// Runs a queued layer's job. It also copies the pixels into the one allocation that the caches and the upload share, on
/// the job's thread: the GUI thread did that for every layer of a frame, one after another.
/// R_INTERFACE_LAYER_SHARED_IN_JOB=0: there, as before.
fn rasterize(kind: &'static str, width: u32, height: u32, job: RasterJob) -> Rastered {
    let started = Instant::now();
    let _job_scope = crate::microprofile::scope_detail(kind, u64::from(width) * u64::from(height));
    let bytes = job();
    let elapsed = started.elapsed();
    let key = content_hash(width, height, &bytes);
    let bytes = if shared_in_job_enabled() { LevelBytes::Shared(bytes.into()) } else { LevelBytes::Owned(bytes) };
    Rastered { bytes, key, elapsed }
}

fn raster_ahead_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("R_INTERFACE_RASTER_AHEAD").as_deref() != Ok("0"))
}

fn shared_in_job_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("R_INTERFACE_LAYER_SHARED_IN_JOB").as_deref() != Ok("0"))
}

/// A raster job's rough cost for largest_first: its pixels, times what its kind takes a pixel against a fill's (measured
/// at 1.5x, FREEZE-1: an image's or text's ~4 to 6 times)
fn raster_cost(p: &PendingRaster) -> u64 {
    let pixels = u64::from(p.width) * u64::from(p.height);
    let kind = match (&p.text, p.image.as_ref().map(|image| image.0.split(':').next().unwrap_or(""))) {
        (Some(_), _) => 6,
        (_, Some("stroke" | "stroke-local" | "fill" | "fill-local" | "fill-straight" | "fill-straight-local" | "shadow" | "straight-shadow")) => 1,
        _ => 4,
    };
    pixels * kind
}

/// Runs `jobs` on this pool's threads, the most expensive first: each thread takes the next unclaimed one, and a large
/// job's own rows split as before (sampling::parallel_rows). The results in the jobs' order. A list split in halves
/// (rayon's own splitting) left a frame's raster step waiting on a thread that held two large jobs: the menu spikes of
/// the owner profile 000923 took 11 ms where the same jobs largest first take 4 to 5 (FREEZE-1).
/// R_INTERFACE_RASTER_LARGEST_FIRST=0: split in the list's order.
fn largest_first<T: Send, R: Send>(jobs: Vec<T>, cost: impl Fn(&T) -> u64, run: impl Fn(T) -> R + Sync) -> Vec<R> {
    let count = jobs.len();
    let mut order: Vec<(u64, usize)> = jobs.iter().enumerate().map(|(i, job)| (cost(job), i)).collect();
    order.sort_by_key(|&(cost, i)| (std::cmp::Reverse(cost), i));
    let slots: Vec<std::sync::Mutex<Option<T>>> = jobs.into_iter().map(|job| std::sync::Mutex::new(Some(job))).collect();
    let results: Vec<std::sync::Mutex<Option<R>>> = (0..count).map(|_| std::sync::Mutex::new(None)).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let claim = || {
        while let Some(&(_, i)) = order.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
            let job = slots[i].lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(job) = job {
                let result = run(job);
                *results[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
            }
        }
    };
    rayon::scope(|scope| {
        for _ in 0..rayon::current_num_threads().min(count) {
            scope.spawn(|_| claim());
        }
    });
    results.into_iter().map(|slot| slot.into_inner().unwrap_or_else(|e| e.into_inner()).expect("every job ran")).collect()
}

fn largest_first_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("R_INTERFACE_RASTER_LARGEST_FIRST").as_deref() != Ok("0"))
}

/// The parts of a `size` rect's crop (`extent` pixels from `at`, in the rect's pixels) where a rounded fill's coverage
/// may be below 1, as [left, top, right, bottom] in the rect's pixels: the rows within `band` of its top and bottom and
/// the columns within `band` of its sides between them, `band` the largest radius rounded up plus 3. Elsewhere
/// corner_coverage_region_on_screen is 1 (no corner reaches; a straight edge's pixel is fully covered).
fn corner_band_regions(size: [u32; 2], radii: [f64; 4], at: [i32; 2], extent: [u32; 2]) -> Vec<[i32; 4]> {
    let [rw, rh] = size.map(|v| v as i32);
    let band = radii.iter().fold(0f64, |m, r| m.max(*r)).ceil().min(1e6) as i32 + 3;
    // Rect rows [0, band) and [rh - band, rh), and the columns [0, band), [rw - band, rw) of the rows between
    let top = band.min(rh);
    let bottom = (rh - band).max(top);
    let left = band.min(rw);
    let right = (rw - band).max(left);
    let regions = [
        (0, 0, rw, top),
        (0, bottom, rw, rh),
        (0, top, left, bottom),
        (right, top, rw, bottom),
    ];
    let [x0, y0] = at;
    let (x1, y1) = (x0 + extent[0] as i32, y0 + extent[1] as i32);
    regions
        .into_iter()
        .map(|(l, t, r, b)| [l.max(x0), t.max(y0), r.min(x1), b.min(y1)])
        .filter(|[l, t, r, b]| l < r && t < b)
        .collect()
}

/// A UIShadow layer's alpha bytes: `size` pixels from the layer's corner `origin`, of the shadow of a `rect` sized box
/// about `centre`, `scale` device pixels to a GUI one
#[allow(clippy::too_many_arguments)]
fn shadow_alpha_bytes(origin: [f64; 2], centre: [f64; 2], size: [u32; 2], rect: [f64; 2], blur: f64, radii: [f64; 4], opacity: f64, scale: f64) -> Vec<u8> {
    let half = [rect[0] / 2., rect[1] / 2.];
    let mut alpha = Vec::with_capacity(size[0] as usize * size[1] as usize);
    for py in 0..size[1] {
        for px in 0..size[0] {
            let p = [origin[0] + px as f64 + 0.5 - centre[0], origin[1] + py as f64 + 0.5 - centre[1]];
            alpha.push(super::shadows::shadow_byte(super::shadows::shadow_share(p, half, radii, blur, scale), opacity));
        }
    }
    alpha
}

#[cfg(not(feature = "native"))]
fn raster_pool() -> Option<&'static rayon::ThreadPool> {
    None
}

/// The pool a frame's layers are rasterized on: threads of their own, so they never wait behind other work handed to
/// the process's global pool (r-object's world draw: its light grid, particles, prewarm). R_INTERFACE_GUI_POOL=0: the
/// global pool.
#[cfg(feature = "native")]
fn raster_pool() -> Option<&'static rayon::ThreadPool> {
    static POOL: std::sync::OnceLock<Option<rayon::ThreadPool>> = std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        if std::env::var("R_INTERFACE_GUI_POOL").as_deref() == Ok("0") {
            return None;
        }
        rayon::ThreadPoolBuilder::new()
            .num_threads(crate::process::affinity_cores().clamp(1, 8))
            .thread_name(|index| format!("r-interface-gui-rayon-{index}"))
            .build()
            .ok()
    })
    .as_ref()
}


fn fill_bands_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("R_INTERFACE_FILL_BANDS").as_deref() != Ok("0"))
}

/// A gradient fill (straight bytes): the pixels the whole field and coverage shade to, made from the field's repeated
/// parts (`rows`, GradientMesh::field_by_rows: a horizontal field's four rows, a vertical one's row periods), shaded
/// once each, with the coverage computed only where it may be below 1 (corner_band_regions). `size`, `radii`,
/// `limit`, `at` and `extent` as corner_coverage_region_on_screen takes them.
fn gradient_fill_bands(
    rows: &super::gradients::FieldRows,
    size: [u32; 2],
    radii: [f64; 4],
    limit: f64,
    at: [i32; 2],
    extent: [u32; 2],
    screen: [i64; 2],
) -> Vec<u8> {
    let [w, h] = extent.map(|v| v as usize);
    let shade = |field: &[f32], coverage: f64, pixel: &mut [u8]| {
        pixel[3] = gpu8(field[3] as f64 / 255. * coverage);
        for c in 0..3 {
            pixel[c] = gpu8(field[c] as f64 / 255.);
        }
    };
    use super::gradients::{FieldRows, RowValues};
    let mut bytes = vec![0; w * h * 4];
    match rows {
        FieldRows::Strip(_) => {
            // (four rows shaded once, copied down)
            let shaded: Vec<Vec<u8>> = (0..4.min(h))
                .map(|p| {
                    let mut row = vec![0; w * 4];
                    for (i, pixel) in row.chunks_exact_mut(4).enumerate() {
                        shade(rows.at(i, p, w), 1., pixel);
                    }
                    row
                })
                .collect();
            for (j, out) in bytes.chunks_exact_mut(w * 4).enumerate() {
                out.copy_from_slice(&shaded[j % 4]);
            }
        }
        FieldRows::Rows(values) => {
            for (out, row) in bytes.chunks_exact_mut(w * 4).zip(values) {
                match row {
                    RowValues::Period(period) => {
                        let mut four = [0u8; 16];
                        for (p, pixel) in four.chunks_exact_mut(4).enumerate() {
                            shade(&period[p * 4..p * 4 + 4], 1., pixel);
                        }
                        for (x, pixel) in out.chunks_exact_mut(4).enumerate() {
                            pixel.copy_from_slice(&four[x % 4 * 4..x % 4 * 4 + 4]);
                        }
                    }
                    RowValues::Whole(field) => {
                        for (pixel, value) in out.chunks_exact_mut(4).zip(field.chunks_exact(4)) {
                            shade(value, 1., pixel);
                        }
                    }
                }
            }
        }
    }
    if !radii.iter().any(|v| *v > 0.) {
        return bytes;
    }
    let [x0, y0] = at;
    for [l, t, r, b] in corner_band_regions(size, radii, at, extent) {
        let coverage = super::coverage::corner_coverage_region_on_screen(
            size[0],
            size[1],
            radii,
            limit,
            l,
            t,
            (r - l) as u32,
            (b - t) as u32,
            super::coverage::corner_blocks_enabled().then_some(screen),
        );
        let pw = (r - l) as usize;
        for (row, line) in coverage.chunks_exact(pw).enumerate() {
            let y = (t - y0) as usize + row;
            for (column, value) in line.iter().enumerate() {
                let x = (l - x0) as usize + column;
                let at = (y * w + x) * 4;
                shade(rows.at(x, y, w), *value, &mut bytes[at..at + 4]);
            }
        }
    }
    bytes
}

fn stroke_bands_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("R_INTERFACE_STROKE_BANDS").as_deref() != Ok("0"))
}

/// A gradient stroke's premultiplied pixels from its coverage and its gradient's field by rows (`rows`,
/// GradientMesh::field_by_rows, `w` pixels a row): what the whole field shades them to (coverage::stroke_alpha_byte,
/// then premultiply), a pixel without coverage left transparent black
fn stroke_strip_pixels(coverage: &[f32], rows: &super::gradients::FieldRows, w: usize) -> Vec<u8> {
    let mut bytes = vec![0; coverage.len() * 4];
    for k in covered(coverage) {
        let p = &mut bytes[k * 4..k * 4 + 4];
        let field = rows.at(k % w, k / w, w);
        p[3] = super::coverage::stroke_alpha_byte(coverage[k] as f64, field[3] as f64);
        for c in 0..3 {
            p[c] = mul_div255(gpu8(field[c] as f64 / 255.), p[3]);
        }
    }
    bytes
}

/// The texture dedupe key of a layer's bytes (upload / run_pending; equal keys are confirmed on the bytes)
fn content_hash(width: u32, height: u32, bytes: &[u8]) -> u64 {
    let mut hasher = rustc_hash::FxHasher::default();
    hasher.write_u32(width);
    hasher.write_u32(height);
    hasher.write_usize(bytes.len());
    let mut words = bytes.chunks_exact(8);
    for word in &mut words {
        hasher.write_u64(u64::from_le_bytes(word.try_into().unwrap()));
    }
    for byte in words.remainder() {
        hasher.write_u8(*byte);
    }
    hasher.finish()
}

/// Whether an unrotated node on the frame target draws nothing because everything it can draw lies
/// outside its clip (or the target): every record draw_node_uncached makes for it is clipped by
/// clip_rect(node) (text by text_clip_rect, inside it) and lies within node_extent. False when unsure.
fn node_offscreen(node: &Value, scale: f64, width: u32, height: u32) -> bool {
    if node["matrix"].is_array() || node["selection"].is_object() || node["caret"].is_object() {
        return false;
    }
    let (w, h) = (width as f64, height as f64);
    let c = clip_rect(node, [0., 0.], scale).unwrap_or([0., 0., w, h]);
    let c = [c[0].max(0.), c[1].max(0.), c[2].min(w), c[3].min(h)];
    if c[2] <= c[0] || c[3] <= c[1] {
        return true;
    }
    // Most nodes are plainly visible: their own rect meets the clip
    let v = &node["rect"];
    let [x, y, rw, rh] = std::array::from_fn(|i| component(v, i, 0.) * scale);
    let [x0, x1] = [x.min(x + rw), x.max(x + rw)];
    let [y0, y1] = [y.min(y + rh), y.max(y + rh)];
    if x1 > c[0] && x0 < c[2] && y1 > c[1] && y0 < c[3] {
        return false;
    }
    let Some(e) = node_extent(node, scale) else {
        return false;
    };
    e[2] <= c[0] || e[0] >= c[2] || e[3] <= c[1] || e[1] >= c[3]
}
/// A generous bound (device px) on what draw_node_uncached draws for an unrotated node: its rect (and
/// absolute position) grown by its border, strokes, shadows and anti-aliasing, and its text lines grown by
/// three glyph sizes and their strokes. None when a value is not finite.
fn node_extent(node: &Value, scale: f64) -> Option<[f64; 4]> {
    // A Path2D draws its stroke only, which its rect (the end points' box) need not hold
    if node["path2d"].is_object() {
        return super::path2d::Stroke::of(node)?.reach(scale);
    }
    let v = &node["rect"];
    let [x, y, rw, rh] = std::array::from_fn(|i| component(v, i, 0.));
    let dev = |a: f64, b: f64| {
        let (p, q) = (a * scale, (a + b) * scale);
        [p.min(q), p.max(q)]
    };
    let [x0, x1] = dev(x, rw);
    let [y0, y1] = dev(y, rh);
    let mut e = [x0, y0, x1, y1];
    let mut union = |b: [f64; 4]| {
        e = [e[0].min(b[0]), e[1].min(b[1]), e[2].max(b[2]), e[3].max(b[3])];
    };
    if let Some(a) = node["absolute"].as_array().filter(|a| a.len() >= 2) {
        let [ax0, ax1] = dev(number(&a[0], x), rw);
        let [ay0, ay1] = dev(number(&a[1], y), rh);
        union([ax0, ay0, ax1, ay1]);
    }
    let r = physical_rect(node, scale).rect;
    union([r.x.min(r.x + r.w), r.y.min(r.y + r.h), r.x.max(r.x + r.w), r.y.max(r.y + r.h)]);
    let mut pad: f64 = 4. + number(&node["border"]["size"], 0.).abs() * scale;
    let mut stroke_pad: f64 = 0.;
    for stroke in array(&node["strokes"]) {
        let grow = (number(&stroke["thickness"], 0.).abs() + number(&stroke["borderOffset"], 0.).abs()) * scale + super::edges::stroke_margin(scale);
        stroke_pad = stroke_pad.max(grow);
    }
    pad += stroke_pad + 4.;
    for shadow in array(&node["shadows"]) {
        let blur = number(&shadow["blur"], 0.).abs() * scale;
        let reach = (component(&shadow["offset"], 0, 0.).abs()
            + component(&shadow["offset"], 1, 0.).abs()
            + component(&shadow["spread"], 0, 0.).abs()
            + component(&shadow["spread"], 1, 0.).abs())
            * scale
            + super::shadows::shadow_reach(blur)
            + 8.;
        pad = pad.max(reach + 8.);
    }
    let text = &node["text"];
    if text.is_object() {
        let text_pad = 8. + stroke_pad + 2. * number(&text["stroke"]["thickness"], 1.).abs().max(1.) * scale;
        let mut boxes = Vec::new();
        if let Some(c) = text["content"].as_array().filter(|c| c.len() >= 4) {
            let (cx, cy) = (number(&c[0], 0.), number(&c[1], 0.));
            let (cw, ch) = (number(&c[2], 0.), number(&c[3], 0.));
            boxes.push([cx.min(cx + cw), cy.min(cy + ch), cx.max(cx + cw), cy.max(cy + ch), text_pad]);
        }
        for line in array(&text["lines"]) {
            let mut ppem: f64 = 0.;
            let mut reach: f64 = 0.;
            let mut back: f64 = 0.;
            for glyph in array(&line["glyphs"]) {
                ppem = ppem.max(component(glyph, 3, 0.).abs());
                reach = reach.max(component(glyph, 2, 0.));
                back = back.min(component(glyph, 2, 0.));
            }
            let xs = ["x", "px", "ux"].map(|k| line.get(k).and_then(Value::as_f64));
            let left = xs.iter().flatten().fold(f64::INFINITY, |a, b| a.min(*b));
            let right = xs.iter().flatten().fold(f64::NEG_INFINITY, |a, b| a.max(*b));
            if !left.is_finite() {
                return None;
            }
            let top = number(&line["top"], 0.);
            let lw = number(&line["width"], 0.).abs().max(reach);
            let lh = number(&line["height"], 0.).abs();
            boxes.push([left + back, top, right + lw, top + lh, text_pad + 3. * ppem]);
        }
        for [bx0, by0, bx1, by1, grow] in boxes {
            union([bx0 - grow, by0 - grow, bx1 + grow, by1 + grow]);
        }
    }
    let e = [e[0] - pad, e[1] - pad, e[2] + pad, e[3] + pad];
    e.iter().all(|v| v.is_finite()).then_some(e)
}

/// Whether a UIShadow is drawn inside its frame: Inset, which the glow of Mode = Text does not take
fn inset_shadow(shadow: &Value) -> bool {
    shadow["inset"] == true && shadow["mode"] != "Text"
}

/// A node's shadows with their places in its list, in the order they are drawn in: by ZIndex (child order among equals),
/// and among equals the ones the frame cuts (ShowBehindParent = false) after the others
/// (fixtures/shadow-probe-behind.luau: a cut first child lies over the second child's shadow)
fn shadows_in_order(node: &Value) -> Vec<(usize, &Value)> {
    let mut shadows: Vec<_> = array(&node["shadows"]).iter().enumerate().collect();
    shadows.sort_by(|a, b| {
        number(&a.1["zIndex"], 0.)
            .total_cmp(&number(&b.1["zIndex"], 0.))
            .then((a.1["behind"] == false).cmp(&(b.1["behind"] == false)))
    });
    shadows
}

/// A shadow's layer box [x0, y0, x1, y1) in device pixels: the spread rect about its offset centre padded by
/// its reach, whole pixels outward; None when the shadow draws nothing
fn shadow_layer_box(r: Rect, shadow: &Value, scale: f64) -> Option<[f64; 4]> {
    let alpha = 1. - number(&shadow["transparency"], 0.);
    if alpha <= 0. || inset_shadow(shadow) || shadow["mode"] == "Text" {
        return None;
    }
    let pad = super::shadows::shadow_reach((number(&shadow["blur"], 0.) * scale).max(0.));
    let w = r.w + component(&shadow["spread"], 0, 0.) * scale;
    let h = r.h + component(&shadow["spread"], 1, 0.) * scale;
    if !(w > 0. && h > 0.) {
        return None;
    }
    let cx = r.x + r.w / 2. + component(&shadow["offset"], 0, 0.) * scale;
    let cy = r.y + r.h / 2. + component(&shadow["offset"], 1, 0.) * scale;
    let b = [(cx - w / 2. - pad).floor(), (cy - h / 2. - pad).floor(), (cx + w / 2. + pad).ceil(), (cy + h / 2. + pad).ceil()];
    (b[2] > b[0] && b[3] > b[1]).then_some(b)
}

/// The screen whose edge leaves out what lies off it in a layer: none for a world GUI's, whose canvas ends elsewhere
/// (engine/export/world_canvas.rs)
fn layer_screen(layer: &Value, scene: &SceneStore) -> Option<[f64; 2]> {
    layer["world"].is_null().then(|| scene.viewport().screen)
}

/// The screen-level shadows whose layer box meets two earlier ones' boxes where those also meet each other,
/// each with the box around those triple overlaps (blended straight there, BlendMode::Image: three overlapping
/// halos drift 3-4 levels under the premultiplied blend, shadow-probe-p). A shadow its frame cuts has no such part
/// (cut_shadow), but lies under later ones as any other does.
fn exact_shadow_boxes(scene: &SceneStore, scale: f64) -> HashMap<(u64, usize), [f64; 4]> {
    let mut exact = HashMap::new();
    let mut boxes: Vec<[f64; 4]> = Vec::new();
    let meet = |a: [f64; 4], b: [f64; 4]| [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])];
    let empty = |b: [f64; 4]| b[0] >= b[2] || b[1] >= b[3];
    let mut visit = |node: &Value, screen: Option<[f64; 2]>| {
        if array(&node["shadows"]).is_empty() || node["matrix"].is_array() || left_out(node, screen) {
            return;
        }
        let rect = physical_rect(node, scale).rect;
        let id = node["id"].as_u64().unwrap_or(0);
        for (index, shadow) in shadows_in_order(node) {
            let Some(b) = shadow_layer_box(rect, shadow, scale) else {
                continue;
            };
            let hits: Vec<_> = boxes.iter().map(|o| meet(*o, b)).filter(|h| !empty(*h)).collect();
            let mut around: Option<[f64; 4]> = None;
            for i in 0..hits.len() {
                for j in i + 1..hits.len() {
                    let t = meet(hits[i], hits[j]);
                    if empty(t) {
                        continue;
                    }
                    around = Some(match around {
                        Some(a) => [a[0].min(t[0]), a[1].min(t[1]), a[2].max(t[2]), a[3].max(t[3])],
                        None => t,
                    });
                }
            }
            if let Some(a) = around.filter(|_| shadow["behind"] != false) {
                exact.insert((id, index), a);
            }
            boxes.push(b);
        }
    };
    let mut layers: Vec<_> = array(scene.layers()).iter().collect();
    layers.sort_by(|a, b| layer_pass(a).cmp(&layer_pass(b)).then(number(&a["displayOrder"], 0.).total_cmp(&number(&b["displayOrder"], 0.))));
    for layer in layers {
        let screen = layer_screen(layer, scene);
        for entry in array(&layer["draw"]) {
            if entry.is_object() {
                if let Some(node) = crate::scene::node_id(&entry["group"]).and_then(|id| scene.node(id)) {
                    visit(node, screen);
                }
            } else if let Some(id) = entry.as_i64().filter(|id| *id > 0)
                && let Some(node) = scene.node(id as u64)
            {
                visit(node, screen);
            }
        }
    }
    exact
}

#[cfg(test)]
mod raster_schedule_tests {
    use super::*;

    /// ui-draw/shadow-zindex: a 135 x 90 px box whose sides fall on pixel centres is hard, with its left and top pixels
    #[test]
    fn a_shadow_without_blur_is_a_hard_box() {
        let bytes = shadow_alpha_bytes([81., 80.], [150., 127.5], [139, 95], [135., 90.], 0., [0.; 4], 1., 1.);
        for (k, alpha) in bytes.iter().enumerate() {
            let (x, y) = (81 + k % 139, 80 + k / 139);
            let inside = (82..217).contains(&x) && (82..172).contains(&y);
            assert_eq!(*alpha, if inside { 255 } else { 0 }, "at {x}, {y}");
        }
    }
    /// fill_coverage (the corners' bands alone) is corner_coverage_region_on_screen over the whole crop, bit for bit:
    /// radii equal, mixed, past half the size, crops inside and at the edges
    #[test]
    fn fill_coverage_is_the_whole_regions() {
        let mut state = 0xA076_1D64_78BD_642Fu64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for case in 0..2500 {
            let unit = |v: u64| (v >> 11) as f64 / (1u64 << 53) as f64;
            let (w, h) = ([1, 2, 5, 17, 60, 143][(next() % 6) as usize], [1, 3, 8, 31, 77, 120][(next() % 6) as usize]);
            let radius = |v: u64, u: f64| [0.0, 1.0, 6.0, 12.5, 40.0, 300.0, u * 25.0][(v % 7) as usize];
            let radii = if next() % 2 == 0 { [radius(next(), unit(next())); 4] } else { [0; 4].map(|_: i32| radius(next(), unit(next()))) };
            let limit = [w.min(h) as f64 / 2.0, w.min(h) as f64 / 2.0 + 0.4, 6.0][(next() % 3) as usize];
            let at = [(next() % w as u64) as i32, (next() % h as u64) as i32];
            let extent = [1 + (next() % (w as u64 - at[0] as u64)) as u32, 1 + (next() % (h as u64 - at[1] as u64)) as u32];
            let screen = [(next() % 7) as i64 - 3, (next() % 7) as i64 - 3];
            let banded = fill_coverage([w, h], radii, limit, at, extent, screen);
            let whole = super::super::coverage::corner_coverage_region_on_screen(w, h, radii, limit, at[0], at[1], extent[0], extent[1], Some(screen));
            let differs = banded.iter().zip(&whole).position(|(a, b)| a.to_bits() != b.to_bits());
            assert!(banded.len() == whole.len() && differs.is_none(), "case {case} at {differs:?}: {w}x{h} {radii:?} {limit} {at:?} {extent:?}");
        }
    }

    /// largest_first runs every job once, the most expensive first, and gives the results in the jobs' own order, also
    /// when a job splits its own work on the same pool
    #[test]
    fn largest_first_keeps_the_jobs_order_and_runs_each_once() {
        use rayon::prelude::*;
        let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap();
        let started = std::sync::Mutex::new(Vec::new());
        let jobs: Vec<u64> = vec![3, 900, 1, 50, 400, 7, 900, 20];
        let results = pool.install(|| {
            largest_first(jobs.clone(), |job| *job, |job| {
                started.lock().unwrap().push(job);
                // (a job's own rows split on the pool too)
                (0..job).into_par_iter().map(|i| i % 7).sum::<u64>()
            })
        });
        assert_eq!(results, jobs.iter().map(|job| (0..*job).map(|i| i % 7).sum::<u64>()).collect::<Vec<_>>());
        let mut ran = started.into_inner().unwrap();
        assert_eq!(ran[..4].iter().copied().max(), Some(900), "the largest are claimed first: {ran:?}");
        ran.sort();
        let mut sorted = jobs.clone();
        sorted.sort();
        assert_eq!(ran, sorted, "each job once");
        assert!(largest_first(Vec::<u64>::new(), |job| *job, |job| job).is_empty());
    }
}
