use super::CpuRenderer;
use anyhow::Result;

/// gpu.rs a_turned_shapes_corners_are_studios without a GPU, so that every machine checks the records' offsets too
#[test]
fn a_turned_shapes_corners_are_studios_on_the_cpu() -> Result<()> {
    let mut cpu = CpuRenderer::new(None);
    crate::render::gpu::tests::turned_corners(&mut |packet| {
        cpu.reset_scene_resources();
        cpu.render(packet)?;
        cpu.readback_rgba()
    })
}

/// gpu.rs a_strokes_border_offset_is_studios without a GPU
#[test]
fn a_strokes_border_offset_is_studios_on_the_cpu() -> Result<()> {
    let mut cpu = CpuRenderer::new(None);
    crate::render::gpu::tests::offset_strokes(&mut |packet| {
        cpu.reset_scene_resources();
        cpu.render(packet)?;
        cpu.readback_rgba()
    })
}

/// gpu.rs an_empty_objects_strokes_are_studios without a GPU
#[test]
fn an_empty_objects_strokes_are_studios_on_the_cpu() -> Result<()> {
    let mut cpu = CpuRenderer::new(None);
    crate::render::gpu::tests::empty_strokes(&mut |packet| {
        cpu.reset_scene_resources();
        cpu.render(packet)?;
        cpu.readback_rgba()
    })
}

/// gpu.rs an_unturned_groups_corners_are_studios without a GPU
#[test]
fn an_unturned_groups_corners_are_studios_on_the_cpu() -> Result<()> {
    let mut cpu = CpuRenderer::new(None);
    crate::render::gpu::tests::group_corners(&mut |packet| {
        cpu.reset_scene_resources();
        cpu.render(packet)?;
        cpu.readback_rgba()
    })
}
