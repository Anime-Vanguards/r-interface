/// Pixel regions at least this large are sampled on the shared worker pool.
pub(crate) const PARALLEL_PIXELS: usize = 8192;
/// Pixels of one queued layer's job (on the raster pool already) past which its rows run in parallel
/// too: the frame's layers are rasterized in parallel, but a frame with a few large ones (a full-screen
/// gradient resized every frame) otherwise waits on the largest alone
pub(crate) const NESTED_PARALLEL_PIXELS: usize = 16 * PARALLEL_PIXELS;
/// Whether work over `pixels` independent pixels splits into parallel rows here
pub(crate) fn parallel_rows(pixels: usize) -> bool {
    pixels >= if rayon::current_thread_index().is_none() { PARALLEL_PIXELS } else { NESTED_PARALLEL_PIXELS }
}
