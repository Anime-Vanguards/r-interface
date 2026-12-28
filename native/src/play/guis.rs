//! r-object's world GUIs drawn by r-interface in this process (r-object's `render::r_interface::InProcess`): the SurfaceGuis, BillboardGuis and name
//! tags of the world, laid out and drawn as r-interface's render service draws r-object's atlases, on a thread of their own with a
//! [`StoryRenderer`] kept warm on the play run's GPU device. An atlas stays on the GPU, but for one with a text whose letters
//! r-object places one by one: those are read from the files beside its rows ([`crate::world_letters`]), and one left on the GPU
//! would show the text as one flat image.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
};

use anyhow::{Result, anyhow};
use serde_json::{Value, json};

use crate::{
    engine::cli::{Args, SceneOutput},
    story_render::{Pixels, RenderOptions, StoryRenderer},
};

/// Where an atlas's answer goes: None for one asked for on the GPU whose letters r-object places (it asks for the rows then),
/// or for a model held in memory that needs the engine's full run (a file then).
type Answer = mpsc::Sender<Option<Result<(Value, Pixels)>>>;

/// One atlas to draw.
enum Job {
    /// A model file named on the command line: the engine arguments, the output directory, offline, left on the GPU
    File(Vec<String>, PathBuf, bool, bool, Answer),
    /// A model held in memory, left on the GPU: its bytes, the engine arguments but the model, offline
    Model(Vec<u8>, Vec<String>, bool, Answer),
}

/// What an atlas held in memory is called in its scene's `source` and its load notes (no file has it).
const IN_MEMORY: &str = "r-interface-play-world-guis.rbxm";
/// The bytes of decoded images the world GUIs' drawer keeps between atlases
const DECODED_BUDGET: usize = 64 << 20;
/// The bytes its image cache (rasterized layers, mip chains, samples) holds at most: atlases whose GUIs change size every
/// frame (a BillboardGui scaled by distance) would otherwise fill the screen drawer's budgets, hundreds of MB
const IMAGE_CACHE_LIMIT: usize = 32 << 20;

/// The drawer r-object calls ([`install`]).
struct Drawer {
    jobs: Mutex<mpsc::Sender<Job>>,
    repo: PathBuf,
    revision: String,
}

/// What r-object files this build's GUI images under (its cache is shared by every process and kept between runs): the
/// running executable by its size and the time it was written, so a rebuilt r-interface draws them afresh; else r-object's
/// `unbuilt`, under which nothing is kept.
fn build_revision() -> String {
    let written = std::env::current_exe().and_then(std::fs::metadata).and_then(|metadata| Ok((metadata.len(), metadata.modified()?)));
    match written.ok().and_then(|(size, modified)| Some((size, modified.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos()))) {
        Some((size, nanos)) => format!("play-{}-{size:x}-{nanos:x}", env!("CARGO_PKG_VERSION")),
        None => "unbuilt".into(),
    }
}

impl r_object::render::r_interface::InProcess for Drawer {
    fn name(&self) -> String {
        "r-interface play (in process)".into()
    }

    fn revision(&self) -> String {
        self.revision.clone()
    }

    fn render(&self, argv: &[String], out: &Path, offline: bool) -> Result<(Value, Vec<u8>)> {
        let drawn = self.draw(argv, out, offline, false).unwrap_or_else(|| Err(anyhow!("r-interface drew no rows")));
        drawn.map(|(result, pixels)| (result, pixels.rgba))
    }

    fn render_texture(&self, argv: &[String], out: &Path, offline: bool) -> Option<Result<(Value, wgpu::Texture)>> {
        Some(self.draw(argv, out, offline, true)?.and_then(texture))
    }

    fn render_model_texture(&self, model: &[u8], args: &[String], offline: bool) -> Option<Result<(Value, wgpu::Texture)>> {
        let args = self.with_repo(args);
        Some(self.ask(|answer| Job::Model(model.to_vec(), args, offline, answer))?.and_then(texture))
    }
}

/// An atlas left on the GPU, as r-object takes it.
fn texture((result, pixels): (Value, Pixels)) -> Result<(Value, wgpu::Texture)> {
    Ok((result, pixels.texture.ok_or_else(|| anyhow!("r-interface drew no texture"))?))
}

impl Drawer {
    /// One atlas drawn on the drawer's thread ([`Atlases::file`]).
    fn draw(&self, argv: &[String], out: &Path, offline: bool, texture: bool) -> Option<Result<(Value, Pixels)>> {
        let args = self.with_repo(argv);
        self.ask(|answer| Job::File(args, out.to_path_buf(), offline, texture, answer))
    }

    /// `argv` with this build as the repo (r-object names its checkout of r-interface as the repo).
    fn with_repo(&self, argv: &[String]) -> Vec<String> {
        let mut args = Vec::with_capacity(argv.len() + 2);
        let mut words = argv.iter();
        while let Some(word) = words.next() {
            if word == "--repo" {
                words.next();
                continue;
            }
            args.push(word.clone());
        }
        args.extend(["--repo".to_string(), self.repo.to_string_lossy().into_owned()]);
        args
    }

    /// The job `job` makes of its answer's sender drawn on the drawer's thread, and its answer.
    fn ask(&self, job: impl FnOnce(Answer) -> Job) -> Option<Result<(Value, Pixels)>> {
        let stopped = || Some(Err(anyhow!("the GUI drawer stopped")));
        let (answer, answered) = mpsc::channel();
        if !self.jobs.lock().is_ok_and(|jobs| jobs.send(job(answer)).is_ok()) {
            return stopped();
        }
        answered.recv().unwrap_or_else(|_| stopped())
    }
}

/// Has r-object draw its GUIs through r-interface in this process, on `gpu`'s device (once a process).
pub fn install(repo: &Path, gpu: Arc<r_object::render::gpu::Gpu>) {
    let (jobs, taken) = mpsc::channel::<Job>();
    let drawer = Arc::new(Drawer { jobs: Mutex::new(jobs), repo: repo.to_path_buf(), revision: build_revision() });
    if !r_object::render::r_interface::draw_in_process(drawer) {
        return;
    }
    // (a new engine for each atlas: its fonts read and parsed once, not for every atlas)
    crate::engine::text::fonts::keep_between_engines();
    let repo = repo.to_path_buf();
    let spawned = thread::Builder::new().name("r-interface-play-guis".into()).spawn(move || {
        let renderer = renderer(repo, gpu);
        let mut atlases = Atlases { renderer, declined: None };
        for job in taken {
            match job {
                Job::File(argv, out, offline, texture, answer) => {
                    let _ = answer.send(atlases.file(&argv, &out, offline, texture));
                }
                Job::Model(model, args, offline, answer) => {
                    let _ = answer.send(atlases.model(model, args, offline));
                }
            }
        }
    });
    if let Err(error) = spawned {
        eprintln!("r-interface play: the GUI drawer did not start: {error}");
    }
}

/// What the drawer draws with: a renderer whose pictures are textures of `gpu`'s own device, as r-object takes them. On a PC without a
/// graphics card it draws on the CPU: the system's software adapter compiles the GUI shaders for a minute or more first, and the
/// SurfaceGuis and BillboardGuis would be missing that long.
fn renderer(repo: PathBuf, gpu: Arc<r_object::render::gpu::Gpu>) -> StoryRenderer {
    let mut renderer = StoryRenderer::new(repo);
    // (every atlas a scene of its own, showing the same images again: decoded once, their pixels kept in one
    // allocation, which the draw caches key on)
    renderer.keep_decoded_images(DECODED_BUDGET);
    renderer.limit_image_cache(IMAGE_CACHE_LIMIT);
    let (device, queue, cache, gpu_note) = (Arc::new(gpu.device.clone()), Arc::new(gpu.queue.clone()), gpu.pipeline_cache.clone(), gpu.clone());
    let software = gpu.is_software();
    renderer.start_gpu(
        move || {
            if software {
                return Ok(crate::render::cpu::HeadlessRenderer::on_cpu_for(device, queue));
            }
            let made = crate::render::gpu::GpuRenderer::new_with_cache(device, queue, cache.as_ref());
            if made.is_ok() && cache.is_some() {
                gpu_note.note_pipeline_made();
            }
            made.map(crate::render::cpu::HeadlessRenderer::from_gpu)
        },
        |_| {},
    );
    renderer
}

/// What an atlas is drawn of: its model's bytes, the engine arguments but the model, offline.
type Atlas = (Vec<u8>, Vec<String>, bool);

/// What the drawer's thread draws the atlases with.
struct Atlases {
    renderer: StoryRenderer,
    /// The run of the last atlas [`Atlases::declines`] left to its rows, which r-object asks for next: laid out once
    declined: Option<(Atlas, SceneOutput)>,
}

impl Atlases {
    /// One atlas, as the render service draws a `/render` with `"pixels": "rgba"` and `"files": false` (serve.rs); left on the
    /// GPU with `texture`, or None ([`Atlases::declines`]).
    fn file(&mut self, argv: &[String], out: &Path, offline: bool, texture: bool) -> Option<Result<(Value, Pixels)>> {
        let mut args = match crate::engine::cli::parse(argv) {
            Ok(args) => args,
            Err(error) => return Some(Err(anyhow::Error::msg(error))),
        };
        args.offline |= offline;
        let atlas = atlas_of(argv, offline);
        let output = match self.declined.take() {
            Some((declined, output)) if atlas.as_ref() == Some(&declined) => Ok(output),
            _ => match crate::engine::cli::try_run_static_model(&args, false) {
                Ok(Some(output)) => Ok(output),
                Ok(None) => crate::engine::cli::run_once(&args),
                Err(error) => Err(error),
            },
        };
        if texture {
            self.declines(atlas, output).map(|output| self.draw(&args, out, offline, true, output))
        } else {
            Some(self.draw(&args, out, offline, false, output))
        }
    }

    /// One atlas held in memory ([`Job::Model`]), as [`Atlases::file`] draws its file with `texture`: nothing read or written on
    /// disk for it (no output directory: the scene, glyphs and images stay in memory). None when the model needs the engine's
    /// full run (`try_run_static_model` declines it: a profile, a dump), which reads it from a file, or ([`Atlases::declines`]).
    fn model(&mut self, model: Vec<u8>, arguments: Vec<String>, offline: bool) -> Option<Result<(Value, Pixels)>> {
        let argv: Vec<String> = ["--model".to_string(), IN_MEMORY.to_string()].into_iter().chain(arguments.iter().cloned()).collect();
        let mut args = match crate::engine::cli::parse(&argv) {
            Ok(args) => args,
            Err(error) => return Some(Err(anyhow::Error::msg(error))),
        };
        args.offline |= offline;
        let output = match crate::engine::cli::try_run_static_model_bytes(&args, &model, false) {
            Ok(Some(output)) => Ok(output),
            Ok(None) => return None,
            Err(error) => Err(error),
        };
        self.declines(Some((model, arguments, offline)), output).map(|output| self.draw(&args, Path::new(""), offline, true, output))
    }

    /// The run of an atlas asked for on the GPU, back to be drawn; None, and the run kept for its rows, when r-object places the
    /// letters of a text in it: left on the GPU, that text would be one flat image.
    fn declines(&mut self, atlas: Option<Atlas>, output: Result<SceneOutput, String>) -> Option<Result<SceneOutput, String>> {
        match output {
            Ok(output) if crate::world_letters::alone_on_a_surface(&output.scene) => {
                self.declined = atlas.map(|atlas| (atlas, output));
                None
            }
            output => Some(output),
        }
    }

    /// The atlas of a run's `output`.
    fn draw(&mut self, args: &Args, out: &Path, offline: bool, texture: bool, output: Result<SceneOutput, String>) -> Result<(Value, Pixels)> {
        let options = RenderOptions { png: true, offline, pixels: true, no_files: true, texture, ..Default::default() };
        let (mut result, pixels) = self.renderer.render(args, out, options, move |_| output, || {})?;
        super::gui_images::note_world(&result["summary"]);
        let pixels = pixels.ok_or_else(|| anyhow!("r-interface drew no pixels"))?;
        result["width"] = json!(pixels.width);
        result["height"] = json!(pixels.height);
        Ok((result, pixels))
    }
}

/// The atlas of a model file named in `argv`, as [`Atlases::model`] is given one; None without a model file.
fn atlas_of(argv: &[String], offline: bool) -> Option<Atlas> {
    let at = argv.iter().position(|word| word == "--model")?;
    let model = std::fs::read(argv.get(at + 1)?).ok()?;
    let arguments = argv[..at].iter().chain(&argv[at + 2..]).cloned().collect();
    Some((model, arguments, offline))
}

#[cfg(test)]
mod tests {
    use rbx_dom_weak::{InstanceBuilder, WeakDom, types::Attributes};

    use super::*;

    /// An atlas of one GUI marked as a `kind`'s content, showing "Hi" on a background of `transparency`.
    fn model(kind: &str, transparency: f32) -> Vec<u8> {
        let mark = Attributes::new().with("RInterfaceWorldGui", kind.to_string());
        let label = InstanceBuilder::new("TextLabel")
            .with_property("Size", rbx_dom_weak::types::UDim2::new(rbx_dom_weak::types::UDim::new(0.0, 60), rbx_dom_weak::types::UDim::new(0.0, 30)))
            .with_property("BackgroundTransparency", transparency)
            .with_property("Text", "Hi")
            .with_property("TextSize", 14.0f32);
        let gui = InstanceBuilder::new("ScreenGui").with_property("IgnoreGuiInset", true).with_property("Attributes", mark).with_child(label);
        let dom = WeakDom::new(InstanceBuilder::new("DataModel").with_child(gui));
        let mut bytes = Vec::new();
        rbx_binary::to_writer(&mut bytes, &dom, dom.root().children()).unwrap();
        bytes
    }

    /// The texels of a 96 x 48 picture on `gpu`.
    fn texels(gpu: &r_object::render::gpu::Gpu, texture: &wgpu::Texture) -> Vec<u8> {
        const ROW: u32 = 96 * 4;
        assert_eq!((texture.width(), texture.height()), (96, 48));
        let padded = ROW.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(padded * 48),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: None };
        encoder.copy_texture_to_buffer(texture.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buffer, layout }, texture.size());
        gpu.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |mapped| mapped.unwrap());
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let mapped = buffer.slice(..).get_mapped_range();
        mapped.chunks_exact(padded as usize).flat_map(|row| &row[..ROW as usize]).copied().collect()
    }

    /// A text whose letters r-object places is never left on the GPU, where it would be one flat image: asked for there, in
    /// memory or by its file, it is declined, and its rows come with the scene and the glyphs.
    #[test]
    fn a_surface_guis_text_is_answered_with_its_letters() {
        let dir = crate::test_dirs::unique("r-interface-play-letters");
        let empty = dir.join("empty-root");
        std::fs::create_dir_all(&empty).unwrap();
        let _fonts = crate::engine::cli::own_fonts_on_this_thread(&dir, &crate::engine::default_repo());
        // (as play draws them, on r-object's device: on a PC without a graphics card its software adapter)
        let gpu = Arc::new(r_object::render::gpu::Gpu::new().unwrap());
        let mut atlases = Atlases { renderer: renderer(crate::engine::default_repo(), gpu.clone()), declined: None };
        let words = |words: &[&str]| words.iter().map(|word| word.to_string()).collect::<Vec<_>>();
        let roots = empty.to_string_lossy().into_owned();
        let view = words(&["--roots", &roots, "--viewport", "64x32", "--scale", "1.5", "--glyph-scale", "1.5", "--time", "0", "--background", "transparent", "--no-snapshots"]);

        let text = model("SurfaceGui", 1.0);
        assert!(atlases.model(text.clone(), view.clone(), true).is_none(), "a text left on the GPU is one flat image");
        let file = dir.join("atlas.rbxm");
        std::fs::write(&file, &text).unwrap();
        let mut argv = view.clone();
        argv.splice(2..2, words(&["--model", &file.to_string_lossy()]));
        let out = dir.join("out");
        assert_eq!(atlases.declined.as_ref().map(|(atlas, _)| atlas), atlas_of(&argv, true).as_ref(), "the same atlas by its file, laid out once");
        assert!(atlases.file(&argv, &out, true, true).is_none());
        assert!(!out.exists(), "nothing is written for an atlas declined");
        let (result, pixels) = atlases.file(&argv, &out, true, false).unwrap().unwrap();
        assert_eq!((pixels.width, pixels.height, pixels.rgba.len()), (96, 48, 96 * 48 * 4));
        assert_eq!(result["summary"]["worldLetters"], json!(true));
        let glyphs: Value = serde_json::from_slice(&std::fs::read(out.join("glyphs.json")).unwrap()).unwrap();
        assert_eq!(glyphs["glyphs"].as_array().unwrap().len(), 2, "H and i");
        assert!(out.join("glyphs.png").is_file() && out.join("scene.json").is_file());

        // (one on a background, and a BillboardGui's: r-object takes their pictures whole, and they stay on the GPU)
        for (kind, transparency) in [("SurfaceGui", 0.0), ("BillboardGui", 1.0)] {
            let (_, pixels) = atlases.model(model(kind, transparency), view.clone(), true).expect(kind).unwrap();
            let left = texels(&gpu, pixels.texture.as_ref().expect(kind));
            std::fs::write(&file, model(kind, transparency)).unwrap();
            let (_, pixels) = atlases.file(&argv, &out, true, false).unwrap().unwrap();
            let drawn = |rgba: &[u8]| rgba.chunks_exact(4).map(|texel| texel[3]).collect::<Vec<_>>();
            assert!(drawn(&left).contains(&255), "{kind}");
            assert_eq!(drawn(&left), drawn(&pixels.rgba), "{kind}: the picture left on the GPU is the one its rows hold");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
