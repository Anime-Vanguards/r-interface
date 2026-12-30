//! A ParticleEmitter2D's particles (the export's `particles2d` node: engine/export.rs `particles_json`), each drawn as its
//! own layer: the texture (its flipbook frame, crossfaded into the next one) over the particle's turned square, sampled as
//! images are (sampling.rs `sample_at`: straight colour, the mip level of the pixel's footprint), tinted by Color and
//! Brightness, faded by Transparency, and filled where a pixel's centre lies inside the square.
//!
//! Blend mixes the two ways a particle lies over what is under it: the layer is premultiplied, colour times alpha, and
//! its alpha is the particle's times (1 - Blend), so a premultiplied draw of it is source-over at Blend 0 and adds its
//! light at Blend 1 (the docs: "0 normal, 1 additive"). A particle's colour times its Brightness is kept up to 1 in the
//! layer's bytes. notes/particles2d.md lists what is still to compare with Studio.

use std::{
    hash::{Hash, Hasher},
    sync::Arc,
};

use serde_json::Value;

use super::sampling::{MipLevel, footprint_length, sample_at};

/// One particle as the node holds it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item {
    pub centre: [f64; 2],
    pub half: [f64; 2],
    /// Degrees, clockwise
    pub rotation: f64,
    pub color: [f64; 3],
    pub transparency: f64,
    pub frame: u32,
    pub next: u32,
    pub fade: f64,
}

/// What a `particles2d` node draws
#[derive(Clone, Debug, PartialEq)]
pub struct Emitter {
    pub texture: String,
    pub blend: f64,
    pub brightness: f64,
    /// The flipbook sheet's columns and rows
    pub grid: [u32; 2],
    /// How far the node's `rect` moved since the items were made (a predicted scroll), GUI pixels
    pub moved: [f64; 2],
    pub items: Vec<Item>,
}

impl Emitter {
    /// The `particles2d` of a node, None for any other
    pub fn of(node: &Value) -> Option<Emitter> {
        let particles = node.get("particles2d")?;
        let number = |value: &Value, fallback: f64| value.as_f64().filter(|n| n.is_finite()).unwrap_or(fallback);
        let pair = |value: &Value| [number(&value[0], 0.0), number(&value[1], 0.0)];
        let rect = pair(&node["rect"]);
        let origin = particles.get("origin").map_or(rect, pair);
        let grid = particles.get("grid").map_or([1, 1], |grid| pair(grid).map(|side| side.clamp(1.0, 64.0) as u32));
        let items = particles["items"]
            .as_array()?
            .iter()
            .filter_map(|item| {
                let values: Vec<f64> = item.as_array()?.iter().map(|value| number(value, 0.0)).collect();
                (values.len() >= 12).then(|| Item {
                    centre: [values[0], values[1]],
                    half: [values[2].max(0.0), values[3].max(0.0)],
                    rotation: values[4],
                    color: [values[5], values[6], values[7]],
                    transparency: values[8].clamp(0.0, 1.0),
                    frame: values[9].max(0.0) as u32,
                    next: values[10].max(0.0) as u32,
                    fade: values[11].clamp(0.0, 1.0),
                })
            })
            .collect();
        Some(Emitter {
            texture: particles["texture"].as_str().unwrap_or_default().to_string(),
            blend: number(&particles["blend"], 0.0).clamp(0.0, 1.0),
            brightness: number(&particles["brightness"], 1.0).max(0.0),
            grid,
            moved: [rect[0] - origin[0], rect[1] - origin[1]],
            items,
        })
    }
}

/// One particle's layer: its whole device pixels (`x`, `y`, `width`, `height`) and how to fill them
#[derive(Clone, Debug)]
pub struct Layer {
    pub x: i64,
    pub y: i64,
    pub width: u32,
    pub height: u32,
    shape: Shape,
}

#[derive(Clone, Copy, Debug)]
struct Shape {
    centre: [f64; 2],
    half: [f64; 2],
    sin: f64,
    cos: f64,
    tint: [f64; 3],
    opacity: f64,
    keep: f64,
    cells: [[f64; 2]; 2],
    grid: [u32; 2],
    fade: f64,
}

impl Layer {
    /// The layer of `item` at device scale `scale`, None when it covers no pixel
    pub fn of(emitter: &Emitter, item: &Item, scale: f64) -> Option<Layer> {
        let centre = [(item.centre[0] + emitter.moved[0]) * scale, (item.centre[1] + emitter.moved[1]) * scale];
        let half = [item.half[0] * scale, item.half[1] * scale];
        if half[0] <= 0.0 || half[1] <= 0.0 || item.transparency >= 1.0 {
            return None;
        }
        let (sin, cos) = item.rotation.to_radians().sin_cos();
        let reach = [half[0] * cos.abs() + half[1] * sin.abs(), half[0] * sin.abs() + half[1] * cos.abs()];
        let (x0, y0) = ((centre[0] - reach[0]).floor(), (centre[1] - reach[1]).floor());
        let (x1, y1) = ((centre[0] + reach[0]).ceil(), (centre[1] + reach[1]).ceil());
        if !(x0.is_finite() && y0.is_finite() && x1 > x0 && y1 > y0) {
            return None;
        }
        let frames = emitter.grid[0] * emitter.grid[1];
        let cell = |frame: u32| {
            let frame = frame.min(frames - 1);
            [f64::from(frame % emitter.grid[0]), f64::from(frame / emitter.grid[0])]
        };
        let shape = Shape {
            centre: [centre[0] - x0, centre[1] - y0],
            half,
            sin,
            cos,
            tint: item.color.map(|channel| channel.max(0.0) * emitter.brightness),
            opacity: 1.0 - item.transparency,
            keep: 1.0 - emitter.blend,
            cells: [cell(item.frame), cell(item.next)],
            grid: emitter.grid,
            fade: if item.next == item.frame { 0.0 } else { item.fade },
        };
        Some(Layer { x: x0 as i64, y: y0 as i64, width: (x1 - x0) as u32, height: (y1 - y0) as u32, shape })
    }

    /// What the pixels depend on, beside the texture and the layer's size (a cache key)
    pub fn key(&self) -> u64 {
        let s = &self.shape;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for value in [s.centre[0], s.centre[1], s.half[0], s.half[1], s.sin, s.cos, s.opacity, s.keep, s.fade]
            .into_iter()
            .chain(s.tint)
            .chain(s.cells.into_iter().flatten())
        {
            value.to_bits().hash(&mut hasher);
        }
        s.grid.hash(&mut hasher);
        hasher.finish()
    }

    /// The part of the layer in the device pixels `x`, `y`, `width`, `height` (a particle larger than a texture keeps the
    /// part that shows)
    pub fn cropped(&self, x: i64, y: i64, width: u32, height: u32) -> Layer {
        let mut shape = self.shape;
        shape.centre = [shape.centre[0] - (x - self.x) as f64, shape.centre[1] - (y - self.y) as f64];
        Layer { x, y, width, height, shape }
    }

    /// The layer's premultiplied RGBA bytes, sampled from `levels` (the texture's mip chain)
    pub fn raster(&self, levels: &Arc<Vec<MipLevel>>) -> Vec<u8> {
        let (width, height) = (self.width as usize, self.height as usize);
        let mut bytes = vec![0u8; width * height * 4];
        let Some(first) = levels.first() else { return bytes };
        let s = self.shape;
        let span = [first.width as f64 / f64::from(s.grid[0]), first.height as f64 / f64::from(s.grid[1])];
        // (the texture coordinates' change over one pixel across and down, in texels: the footprint's mip level)
        let across = [s.cos / (2.0 * s.half[0]) * span[0], -s.sin / (2.0 * s.half[1]) * span[1]];
        let down = [s.sin / (2.0 * s.half[0]) * span[0], s.cos / (2.0 * s.half[1]) * span[1]];
        let lod = footprint_length(across, down).max(1e-9).log2();
        let at = |cell: [f64; 2], u: f64, v: f64| {
            sample_at(levels, (cell[0] + u) / f64::from(s.grid[0]), (cell[1] + v) / f64::from(s.grid[1]), lod, false, false)
        };
        for row in 0..height {
            for column in 0..width {
                let d = [column as f64 + 0.5 - s.centre[0], row as f64 + 0.5 - s.centre[1]];
                let along = (d[0] * s.cos + d[1] * s.sin) / s.half[0];
                let across = (-d[0] * s.sin + d[1] * s.cos) / s.half[1];
                if !(-1.0..1.0).contains(&along) || !(-1.0..1.0).contains(&across) {
                    continue;
                }
                let (u, v) = ((along + 1.0) / 2.0, (across + 1.0) / 2.0);
                let mut texel = at(s.cells[0], u, v).map(f64::from);
                if s.fade > 0.0 {
                    let next = at(s.cells[1], u, v);
                    for channel in 0..4 {
                        texel[channel] += (f64::from(next[channel]) - texel[channel]) * s.fade;
                    }
                }
                let alpha = texel[3] * s.opacity;
                if alpha <= 0.0 {
                    continue;
                }
                let pixel = &mut bytes[(row * width + column) * 4..][..4];
                for channel in 0..3 {
                    pixel[channel] = byte(texel[channel] * s.tint[channel] * alpha);
                }
                pixel[3] = byte(alpha * s.keep);
            }
        }
        bytes
    }
}

fn byte(value: f64) -> u8 {
    (value * 255.0).round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn white(width: usize, height: usize) -> Arc<Vec<MipLevel>> {
        Arc::new(super::super::sampling::texture_levels(width, height, Arc::from(vec![255u8; width * height * 4])))
    }

    fn node(items: Value, blend: f64) -> Value {
        json!({"rect": [0, 0, 10, 10], "particles2d": {"texture": "rbxasset://x.png", "blend": blend, "brightness": 1, "origin": [0, 0], "items": items}})
    }

    /// An unturned white particle 4 GUI pixels across at 1.5x fills the 6 device pixels its square covers, opaque white
    #[test]
    fn an_unturned_particle_fills_its_square() {
        let emitter = Emitter::of(&node(json!([[10, 10, 2, 2, 0, 1, 1, 1, 0, 0, 0, 0]]), 0.0)).unwrap();
        let layer = Layer::of(&emitter, &emitter.items[0], 1.5).unwrap();
        assert_eq!((layer.x, layer.y, layer.width, layer.height), (12, 12, 6, 6));
        let bytes = layer.raster(&white(8, 8));
        assert!(bytes.chunks_exact(4).all(|pixel| pixel == [255, 255, 255, 255]), "{bytes:?}");
    }

    /// Blend 1 keeps the colour and gives the layer no alpha: drawn premultiplied it adds its light to what is under it
    #[test]
    fn an_additive_particle_has_colour_and_no_alpha() {
        let emitter = Emitter::of(&node(json!([[10, 10, 2, 2, 0, 1, 0.5, 0, 0.5, 0, 0, 0]]), 1.0)).unwrap();
        let bytes = Layer::of(&emitter, &emitter.items[0], 1.0).unwrap().raster(&white(8, 8));
        assert!(bytes.chunks_exact(4).all(|pixel| pixel == [128, 64, 0, 0]), "{bytes:?}");
    }

    /// A particle turned 45 degrees covers a diamond: its layer's corners stay empty and its centre is filled
    #[test]
    fn a_turned_particle_leaves_its_corners_empty() {
        let emitter = Emitter::of(&node(json!([[20, 20, 5, 5, 45, 1, 1, 1, 0, 0, 0, 0]]), 0.0)).unwrap();
        let layer = Layer::of(&emitter, &emitter.items[0], 1.0).unwrap();
        let bytes = layer.raster(&white(16, 16));
        let alpha = |x: usize, y: usize| bytes[(y * layer.width as usize + x) * 4 + 3];
        let (w, h) = (layer.width as usize, layer.height as usize);
        assert_eq!([alpha(0, 0), alpha(w - 1, 0), alpha(0, h - 1), alpha(w - 1, h - 1)], [0; 4]);
        assert_eq!(alpha(w / 2, h / 2), 255);
    }

    /// The node's rect moved since the items were made (a predicted scroll): the particles move with it
    #[test]
    fn a_moved_rect_moves_the_particles() {
        let mut value = node(json!([[10, 10, 2, 2, 0, 1, 1, 1, 0, 0, 0, 0]]), 0.0);
        value["rect"] = json!([0, 5, 10, 10]);
        let emitter = Emitter::of(&value).unwrap();
        let layer = Layer::of(&emitter, &emitter.items[0], 1.0).unwrap();
        assert_eq!((layer.x, layer.y), (8, 13));
    }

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

    /// A flipbook frame samples its own cell of the sheet: a 2 x 2 sheet whose second cell is red
    #[test]
    fn a_flipbook_frame_samples_its_cell() {
        let mut rgba = vec![255u8; 16 * 16 * 4];
        for y in 0..8 {
            for x in 8..16 {
                rgba[(y * 16 + x) * 4 + 1] = 0;
                rgba[(y * 16 + x) * 4 + 2] = 0;
            }
        }
        let levels = Arc::new(super::super::sampling::texture_levels(16, 16, Arc::from(rgba)));
        let mut value = node(json!([[10, 10, 4, 4, 0, 1, 1, 1, 0, 1, 2, 0]]), 0.0);
        value["particles2d"]["grid"] = json!([2, 2]);
        let emitter = Emitter::of(&value).unwrap();
        let layer = Layer::of(&emitter, &emitter.items[0], 1.0).unwrap();
        let bytes = layer.raster(&levels);
        let middle = (layer.height as usize / 2 * layer.width as usize + layer.width as usize / 2) * 4;
        assert_eq!(&bytes[middle..middle + 4], &[255, 0, 0, 255]);
    }
}
