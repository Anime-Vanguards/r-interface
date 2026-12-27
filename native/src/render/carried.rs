//! What a batch of saved scenes remembers of the scenes before the one it draws: for each layer, mask and field kept by
//! what shapes its pixels, the key and a hash of the pixels, not the pixels. Two scenes that make other pixels under one
//! key are found when the second is drawn, which a cache carried from scene to scene showed only where it was still kept.
use rustc_hash::{FxHashMap, FxHasher};
use std::cell::RefCell;
use std::hash::{Hash, Hasher};

#[derive(Default)]
struct Carried {
    pixels: FxHashMap<(&'static str, u64), u64>,
    /// How often each kind was made again under a key an earlier draw used, and so compared
    compared: std::collections::BTreeMap<&'static str, u64>,
    differed_ever: u64,
    differed: Vec<String>,
}
thread_local! {
    static CARRIED: RefCell<Option<Carried>> = const { RefCell::new(None) };
}

/// Remembers this thread's draws from now on (headless.rs `--batch`)
pub fn remember() {
    CARRIED.with(|carried| *carried.borrow_mut() = Some(Carried::default()));
}

/// Whether this thread's draws are remembered
pub(crate) fn remembering() -> bool {
    CARRIED.with(|carried| carried.borrow().is_some())
}

/// The keys that gave other pixels than an earlier draw's, since the last call
pub fn take_differed() -> Vec<String> {
    CARRIED.with(|carried| carried.borrow_mut().as_mut().map(|carried| std::mem::take(&mut carried.differed)).unwrap_or_default())
}

/// Since [`remember`]: the comparisons with an earlier draw's pixels by kind, and how many found other pixels
pub fn compared() -> (std::collections::BTreeMap<&'static str, u64>, u64) {
    CARRIED.with(|carried| carried.borrow().as_ref().map(|carried| (carried.compared.clone(), carried.differed_ever)).unwrap_or_default())
}

/// The key of a layer made from an image, which names the image by its address, with `content` (a hash of the image's
/// pixels) in the address's place: the same image has another address in another scene.
pub(crate) fn image_key(key: &str, address: usize, content: u64) -> String {
    key.replace(&address.to_string(), &format!("image {content:x}"))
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
        match carried.pixels.entry((kind, key)) {
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(hash);
            }
            std::collections::hash_map::Entry::Occupied(entry) => {
                *carried.compared.entry(kind).or_default() += 1;
                if *entry.get() != hash {
                    carried.differed_ever += 1;
                    carried.differed.push(format!("{kind} {key:x}"));
                }
            }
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
        let (compared, differed) = compared();
        assert_eq!((compared.get("layer"), compared.get("mask"), differed), (Some(&2), None, 1));
    }

    #[test]
    fn a_layer_of_an_image_is_compared_wherever_the_image_lies() {
        let key = |address: usize| format!("[\"image-local\",{address},[1.0,2.0]]");
        assert_eq!(image_key(&key(140_000_001), 140_000_001, 7), image_key(&key(150_000_002), 150_000_002, 7));
        assert_ne!(image_key(&key(140_000_001), 140_000_001, 7), image_key(&key(140_000_001), 140_000_001, 8), "another image at the same address");
    }
}
