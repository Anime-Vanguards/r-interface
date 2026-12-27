//! What a batch of saved scenes remembers of the scenes before the one it draws: for each layer, mask and field kept by
//! what shapes its pixels, the key and a hash of the pixels, not the pixels. Two scenes that make other pixels under one
//! key are found when the second is drawn, which a cache carried from scene to scene showed only where it was still kept.
use rustc_hash::{FxHashMap, FxHasher};
use std::cell::RefCell;
use std::hash::{Hash, Hasher};

#[derive(Default)]
struct Carried {
    pixels: FxHashMap<(&'static str, u64), u64>,
    differed: Vec<String>,
}
thread_local! {
    static CARRIED: RefCell<Option<Carried>> = const { RefCell::new(None) };
}

/// Remembers this thread's draws from now on (headless.rs `--batch`)
pub fn remember() {
    CARRIED.with(|carried| *carried.borrow_mut() = Some(Carried::default()));
}

/// The keys that gave other pixels than an earlier draw's, since the last call
pub fn take_differed() -> Vec<String> {
    CARRIED.with(|carried| carried.borrow_mut().as_mut().map(|carried| std::mem::take(&mut carried.differed)).unwrap_or_default())
}

/// `pixels` (hashed by the closure) were just made under `key`, which names all that shapes them
pub(crate) fn made<K: Hash + ?Sized>(kind: &'static str, key: &K, pixels: impl FnOnce(&mut FxHasher)) {
    CARRIED.with(|carried| {
        let mut carried = carried.borrow_mut();
        let Some(carried) = carried.as_mut() else { return };
        let mut hasher = FxHasher::default();
        pixels(&mut hasher);
        let hash = hasher.finish();
        let mut hasher = FxHasher::default();
        key.hash(&mut hasher);
        let key = hasher.finish();
        if *carried.pixels.entry((kind, key)).or_insert(hash) != hash {
            carried.differed.push(format!("{kind} {key:x}"));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn other_pixels_under_a_key_an_earlier_scene_used_are_found() {
        let draw = |kind, key: &str, pixels: &[u8]| made(kind, key, |hash| pixels.hash(hash));
        draw("layer", "a", &[1]);
        assert!(take_differed().is_empty(), "nothing is remembered before remember()");
        remember();
        draw("layer", "a", &[1, 2, 3]);
        draw("layer", "b", &[3, 2, 1]);
        draw("mask", "a", &[9]);
        draw("layer", "a", &[1, 2, 3]);
        assert!(take_differed().is_empty());
        draw("layer", "b", &[3, 2, 2]);
        assert_eq!(take_differed().len(), 1);
        assert!(take_differed().is_empty(), "each is told once");
    }
}
