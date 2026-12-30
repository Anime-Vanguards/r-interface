//! The asset files a play run's scripts load (the animations a character's Animate plays, sounds, the images and meshes
//! scripts read), downloaded by this process: as anyone can have them, with no account, no API key and no program to
//! install or name. The engine would ask an asset worker, which a release build has none of.
//!
//! Where a worker is there (the engine's own lookup: `R_ENGINE_ASSET_WORKER`), it is asked, as before: it can have assets of
//! the game's that are not public.

use std::{path::Path, sync::Arc};

use super::{Engine, animation, fetches, project::model_assets::AssetWorker};
use crate::download::Downloader;

#[cfg(feature = "test-support")]
static TEST_DELIVERY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Installed by the host unit-test executable before its first test.
#[cfg(feature = "test-support")]
pub extern "C" fn use_test_delivery() {
    TEST_DELIVERY.store(true, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(feature = "test-support")]
pub fn test_delivery_enabled() -> bool {
    cfg!(test) || TEST_DELIVERY.load(std::sync::atomic::Ordering::Relaxed)
}

/// Has `engine`, a side of a play run, download what its scripts load; `live`: beside the frames of a window.
pub fn load(engine: &Engine, live: bool) {
    animation::enable(engine, animation::Loading { directories: Vec::new(), download: true });
    let repo = &engine.options.repo;
    // Run tests as on a machine without a worker. Even a repository with no named response stays offline.
    #[cfg(feature = "test-support")]
    let testing = test_delivery_enabled();
    #[cfg(not(feature = "test-support"))]
    let testing = cfg!(test);
    if testing || AssetWorker::executable(repo).is_err() {
        #[cfg(any(test, feature = "test-support"))]
        let downloader = if testing { crate::download::fixtures::public_downloader(repo) } else { Downloader::public(repo) };
        #[cfg(not(any(test, feature = "test-support")))]
        let downloader = Downloader::public(repo);
        engine.set_asset_download(Arc::new(move |uri, out| fetch(&downloader, uri, out)));
    }
    if live {
        fetches::prepare(engine);
    }
}

/// Downloads asset `uri` (the engine's `rbxassetid://<id>[?version=<version>]`) into `out`, whole or not at all.
pub fn fetch(downloader: &Downloader, uri: &str, out: &Path) -> Result<(), String> {
    // (a content id spells a pinned version with `&`)
    let asset = crate::resolve::asset_ref(&uri.replacen('?', "&", 1)).unwrap_or_else(|| Err(format!("unsupported content uri: {uri}")))?;
    let fetched = downloader.fetch_asset(&asset, false, false, None).map_err(|error| {
        // (the downloader's hint is how to sign in, which is not done here)
        let refused = ["(401", "(403", "HTTP 401", "HTTP 403"].iter().any(|code| error.contains(code));
        if refused { format!("asset {asset} is not public, and the assets scripts load are downloaded without signing in") } else { error }
    })?;
    let bytes = std::fs::read(&fetched.file).map_err(|error| format!("asset {asset}: {error}"))?;
    crate::download::write_atomic(out, &bytes)
}
