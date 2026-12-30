//! Font (family, weight, style) -> face file -> parsed OpenType font,
//! using the local Studio install for rbxasset:// and the renderer's asset cache for rbxassetid://
//! (cloud) faces, plus the measured fallback order and Enum.Font faces (the emulator's data/font-enums.json, compiled in).
//!
//! Path strings keep the content root as Studio reports it (`{ContentRoot}/fonts/...`, so `.../content/` gives
//! `.../content//fonts/...`), because face paths are what the scene export writes into its font registry.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};

use serde_json::Value;

use crate::resolve::AssetRef;

use super::opentype::Font;

/// Index of a face in the registry. Faces are distinct objects even when they share a file: each
/// (family, weight, style) request resolves to its own face and the fallbacks are faces of their own.
pub type FaceId = u32;

#[derive(Debug)]
pub struct Face {
    pub id: FaceId,
    pub path: Arc<str>,
    pub font: Arc<Font>,
    pub weight: f64,
    pub style: String,
    pub family: String,
    pub substituted: bool,
    /// The weight and style the text asked for, which its fallbacks are picked by
    pub asked: (f64, String),
}

/// Where fonts come from: the cache directory (`assets/` cloud fonts), Studio's content folder or a frozen set
#[derive(Clone, Debug)]
pub struct FontPaths {
    pub cache: String,
    /// None: discover like Fonts.ContentRoot ([`discover_content_root`]).
    pub content_root: Option<String>,
    /// A frozen font set (R_INTERFACE_FONT_ROOT; tools/engine/golden.mjs) read instead of the Studio
    /// install's fonts and the cache's cloud fonts: `studio/` laid out like the install (`content/fonts`,
    /// `ExtraContent/...`) and `assets/` like the cache. Studio updates and a cleared cache then leave
    /// golden output alone. The content root stays the install's (image variants).
    pub fonts: Option<String>,
}

impl FontPaths {
    /// Paths for a checkout at `root` (forward slashes, as runtime/paths.luau derives them).
    pub fn for_repo(root: &str) -> FontPaths {
        let root = normalize(root);
        let root = root.trim_end_matches('/').to_string();
        FontPaths {
            // The state dir (R_INTERFACE_STATE_DIR / R_INTERFACE_CACHE_DIR, default <root>/.cache; crate::state_dir)
            cache: normalize(&crate::state_dir(std::path::Path::new(&root)).to_string_lossy()),
            content_root: None,
            fonts: crate::engine::env::var("R_INTERFACE_FONT_ROOT").filter(|dir| !dir.is_empty()).map(|dir| normalize(&dir).trim_end_matches('/').to_string()),
        }
    }
}

fn normalize(path: &str) -> String {
    path.replace('\\', "/")
}

fn is_dir(path: &str) -> bool {
    std::fs::metadata(path).map(|meta| meta.is_dir()).unwrap_or(false)
}

fn is_file(path: &str) -> bool {
    std::fs::metadata(path).map(|meta| meta.is_file()).unwrap_or(false)
}

/// A listed entry's kind from the listing itself (no query per entry); a symbolic link is followed,
/// as is_dir / is_file do
fn entry_kind(entry: &std::fs::DirEntry, path: &str) -> (bool, bool) {
    match entry.file_type() {
        Ok(kind) if !kind.is_symlink() => (kind.is_dir(), kind.is_file()),
        _ => (is_dir(path), is_file(path)),
    }
}

/// `Fonts.ContentRoot`: the Studio content folder [`crate::studio::content_folder`] finds (R_INTERFACE_ROBLOX_CONTENT, then the
/// Studio install: the Studio locator's as Lune's `roblox.studioContentPath`, the newest `%LOCALAPPDATA%/Roblox/Versions/*`
/// with Studio fonts, under WSL the Windows side's), in forward slashes. The lookup is kept while its folder is there, so a
/// Studio auto-update that removes an old `version-*` directory finds the new one without restarting the process.
pub fn discover_content_root() -> Option<String> {
    crate::studio::content_folder().map(|found| normalize(&found.content.to_string_lossy()))
}

/// `string.match(ContentRoot, "^(.*)/content/?$")`.
fn version_root(content: &str) -> Option<String> {
    if let Some(stripped) = content.strip_suffix("/content/") {
        return Some(stripped.to_string());
    }
    content.strip_suffix("/content").map(|stripped| stripped.to_string())
}

fn is_font_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".ttf") || lower.ends_with(".otf") || lower.ends_with(".json") || lower.ends_with(".ttc")
}

const FAMILY_REDIRECTS: [(&str, &str); 2] = [
    ("rbxasset://fonts/families/GothamSSm.json", "rbxasset://fonts/families/Montserrat.json"),
    ("rbxasset://fonts/families/Arial.json", "rbxasset://fonts/families/Arimo.json"),
];

/// The families a character its text's own face lacks is looked for in first, each in the weight and style the text asks for, as
/// a label in that family would have it ([`client_face`]). Measured (Studio 0.751, 1.5x, recording ui-text/text-fallback-weights,
/// 24 faces): the Greek of FredokaOne is as wide as Source Sans Pro's own at 400, 500, 600, 700 and in italics, its Cyrillic at 900
/// is wider than at 700 (the family has a Black), and Hebrew has Arimo's widths at 400, 500, 600 and 700, 700's at 900 too.
const FALLBACK_FAMILIES: [&str; 2] = ["rbxasset://fonts/families/SourceSansPro.json", "rbxasset://fonts/families/Arimo.json"];

/// The files after them, the same for every weight and style: the emoji fonts, then one for each script (the same recording).
const FALLBACK_FILES: [&str; 10] = [
    "rbxasset://fonts/RobloxEmoji.ttf",
    "rbxasset://fonts/TwemojiMozilla.ttf",
    "rbxasset://fonts/NotoSansThaiUI-Regular.ttf",
    "rbxasset://fonts/NotoNaskhArabicUI-Regular.ttf",
    "rbxasset://fonts/NotoSansDevanagariUI-Regular.ttf",
    "rbxasset://fonts/NotoSansBengaliUI-Regular.ttf",
    "rbxasset://fonts/NotoSansGeorgian-Regular.ttf",
    "rbxasset://fonts/NotoSansKhmerUI-Regular.ttf",
    "rbxasset://fonts/NotoSansMyanmarUI-Regular.ttf",
    "rbxasset://fonts/NotoSansSinhalaUI-Regular.ttf",
];

const CLOUD_FALLBACK_FILES: [&str; 1] = ["rbxassetid://123924484074402"];

fn weight_name(name: &str) -> Option<f64> {
    Some(match name {
        "Thin" => 100.0,
        "ExtraLight" => 200.0,
        "Light" => 300.0,
        "Regular" => 400.0,
        "Medium" => 500.0,
        "SemiBold" => 600.0,
        "Bold" => 700.0,
        "ExtraBold" => 800.0,
        "Heavy" => 900.0,
        _ => return None,
    })
}

struct FamilyFace {
    name: String,
    weight: f64,
    style: String,
    asset_id: String,
}

struct Family {
    faces: Vec<FamilyFace>,
}

struct CachedFontDir {
    stamps: Vec<(PathBuf, r_engine::files::Stamp)>,
    files: Arc<HashSet<String>>,
}

fn enum_faces() -> Arc<HashMap<String, Vec<String>>> {
    static FACES: OnceLock<Arc<HashMap<String, Vec<String>>>> = OnceLock::new();
    FACES
        .get_or_init(|| {
            r_engine::alloc::long_lived(|| {
                let mut map = HashMap::new();
                if let Ok(Value::Object(data)) = serde_json::from_slice::<Value>(r_engine::data::FONT_ENUMS)
                    && let Some(Value::Object(from_enum)) = data.get("fromEnum")
                {
                    for (name, face) in from_enum {
                        if let Some(parts) = face.as_array() {
                            let parts = parts.iter().map(|part| part.as_str().unwrap_or("").to_string()).collect();
                            map.insert(name.clone(), parts);
                        }
                    }
                }
                Arc::new(map)
            })
        })
        .clone()
}

fn font_dirs_cache() -> &'static RwLock<HashMap<(String, bool, bool), CachedFontDir>> {
    static CACHE: OnceLock<RwLock<HashMap<(String, bool, bool), CachedFontDir>>> = OnceLock::new();
    CACHE.get_or_init(|| r_engine::alloc::long_lived(|| RwLock::new(HashMap::new())))
}

/// A process that lays text out in many engines one after another without being a service ([`keep_between_engines`])
static KEEP_BETWEEN_ENGINES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// This process keeps its fonts from engine to engine as a service keeps them between its runs (font directories'
/// listings, family files and parsed fonts, each checked against its file on every use), without
/// keeping anything else a service keeps: `r-interface play`'s world GUIs, a new engine for each atlas (play::guis).
pub fn keep_between_engines() {
    KEEP_BETWEEN_ENGINES.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Whether fonts are kept between runs or engines ([`keep_between_engines`])
pub(crate) fn keeping() -> bool {
    r_engine::lua::modules::keeping_between_runs() || KEEP_BETWEEN_ENGINES.load(std::sync::atomic::Ordering::Relaxed)
}

/// The parsed families by path, each with the stamp of the file it was read from
type FamiliesCache = RwLock<HashMap<String, (r_engine::files::Stamp, Option<Arc<Family>>)>>;
/// The parsed fonts by path, each with the stamp of the file it was read from
type ParsedFontsCache = RwLock<HashMap<String, (r_engine::files::Stamp, Result<Arc<Font>, String>)>>;

fn families_cache() -> &'static FamiliesCache {
    static CACHE: OnceLock<FamiliesCache> = OnceLock::new();
    CACHE.get_or_init(|| r_engine::alloc::long_lived(|| RwLock::new(HashMap::new())))
}

fn parsed_fonts_cache() -> &'static ParsedFontsCache {
    static CACHE: OnceLock<ParsedFontsCache> = OnceLock::new();
    CACHE.get_or_init(|| r_engine::alloc::long_lived(|| RwLock::new(HashMap::new())))
}

/// Single-flight deduplication for cold font/family cache misses: concurrent threads
/// requesting the same key share one parse/load instead of duplicating I/O and CPU work.
struct FlightSlot<V> {
    state: Mutex<Option<Option<V>>>,
    ready: Condvar,
}

pub(crate) struct SingleFlight<K, V> {
    inflight: Mutex<HashMap<K, Arc<FlightSlot<V>>>>,
}

impl<K: Eq + std::hash::Hash + Clone, V: Clone> SingleFlight<K, V> {
    pub(crate) fn new() -> Self {
        Self { inflight: Mutex::new(HashMap::new()) }
    }

    pub(crate) fn run(&self, key: K, compute: impl FnOnce() -> V) -> V {
        let slot = {
            let mut map = self.inflight.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(existing) = map.get(&key) {
                Err(existing.clone())
            } else {
                let slot = Arc::new(FlightSlot { state: Mutex::new(None), ready: Condvar::new() });
                map.insert(key.clone(), slot.clone());
                Ok(slot)
            }
        };
        match slot {
            Err(existing) => {
                let mut guard = existing.state.lock().unwrap_or_else(|p| p.into_inner());
                while guard.is_none() {
                    guard = existing.ready.wait(guard).unwrap_or_else(|p| p.into_inner());
                }
                match guard.as_ref().unwrap() {
                    Some(value) => value.clone(),
                    // Leader panicked: recompute locally rather than deadlocking or propagating poison.
                    None => compute(),
                }
            }
            Ok(owned) => {
                struct Cleanup<'a, K: Eq + std::hash::Hash + Clone, V> {
                    flight: &'a SingleFlight<K, V>,
                    key: K,
                    slot: Arc<FlightSlot<V>>,
                    finished: bool,
                }
                impl<K: Eq + std::hash::Hash + Clone, V> Drop for Cleanup<'_, K, V> {
                    fn drop(&mut self) {
                        if !self.finished {
                            self.flight.inflight.lock().unwrap_or_else(|p| p.into_inner()).remove(&self.key);
                            *self.slot.state.lock().unwrap_or_else(|p| p.into_inner()) = Some(None);
                            self.slot.ready.notify_all();
                        }
                    }
                }
                let mut guard = Cleanup { flight: self, key, slot: owned, finished: false };
                let value = compute();
                guard.flight.inflight.lock().unwrap_or_else(|p| p.into_inner()).remove(&guard.key);
                *guard.slot.state.lock().unwrap_or_else(|p| p.into_inner()) = Some(Some(value.clone()));
                guard.finished = true;
                guard.slot.ready.notify_all();
                value
            }
        }
    }
}

/// Cold family and font reads in flight, by path and stamp
type FamilyFlight = SingleFlight<(String, r_engine::files::Stamp), Option<Arc<Family>>>;
type FontFlight = SingleFlight<(String, r_engine::files::Stamp), Result<Arc<Font>, String>>;

fn family_flight() -> &'static FamilyFlight {
    static FLIGHT: OnceLock<FamilyFlight> = OnceLock::new();
    FLIGHT.get_or_init(|| r_engine::alloc::long_lived(SingleFlight::new))
}

fn font_flight() -> &'static FontFlight {
    static FLIGHT: OnceLock<FontFlight> = OnceLock::new();
    FLIGHT.get_or_init(|| r_engine::alloc::long_lived(SingleFlight::new))
}

fn scan_font_dir(
    directory: &str,
    recursive: bool,
    skip_fonts_json: bool,
    stamps: &mut Vec<(PathBuf, r_engine::files::Stamp)>,
    files: &mut HashSet<String>,
) {
    let dir_path = Path::new(directory);
    if let Some(stamp) = r_engine::files::stamp(dir_path) {
        stamps.push((dir_path.to_path_buf(), stamp));
    }
    let Ok(entries) = std::fs::read_dir(dir_path) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = format!("{directory}/{name}");
        if recursive {
            if entry_kind(&entry, &path).0 {
                scan_font_dir(&path, true, skip_fonts_json, stamps, files);
            } else if (!skip_fonts_json || name != "fonts.json") && is_font_file(&name) {
                files.insert(path);
            }
        } else if (!skip_fonts_json || name != "fonts.json") && is_font_file(&name) && entry_kind(&entry, &path).1 {
            files.insert(path);
        }
    }
}

fn preload_font_dir(directory: &str, recursive: bool, skip_fonts_json: bool) -> Arc<HashSet<String>> {
    let keep = keeping();
    if keep {
        let cache = font_dirs_cache().read().unwrap();
        if let Some(entry) = cache.get(&(directory.to_string(), recursive, skip_fonts_json))
            && entry.stamps.iter().all(|(path, stamp)| r_engine::files::stamp(path) == Some(*stamp))
        {
            return entry.files.clone();
        }
    }
    let mut stamps = Vec::new();
    let mut files = HashSet::new();
    if keep {
        r_engine::alloc::long_lived(|| {
            scan_font_dir(directory, recursive, skip_fonts_json, &mut stamps, &mut files);
        });
        let files = r_engine::alloc::long_lived(|| Arc::new(files));
        if !stamps.is_empty() {
            r_engine::alloc::long_lived(|| {
                font_dirs_cache().write().unwrap().insert(
                    (directory.to_string(), recursive, skip_fonts_json),
                    CachedFontDir { stamps, files: files.clone() },
                );
            });
        }
        files
    } else {
        scan_font_dir(directory, recursive, skip_fonts_json, &mut stamps, &mut files);
        Arc::new(files)
    }
}

fn parse_family_file(path: &str) -> Option<Arc<Family>> {
    let bytes = std::fs::read(path).ok()?;
    let Value::Object(data) = serde_json::from_slice::<Value>(&bytes).ok()? else {
        return None;
    };
    let faces = data.get("faces").filter(|faces| !faces.is_null() && faces.as_bool() != Some(false))?;
    let list: Vec<&Value> = match faces {
        Value::Array(items) => items.iter().collect(),
        Value::Object(map) => map.values().collect(),
        _ => Vec::new(),
    };
    let faces = list
        .into_iter()
        .map(|face| FamilyFace {
            name: face.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
            weight: face.get("weight").and_then(Value::as_f64).unwrap_or(f64::NAN),
            style: face.get("style").and_then(Value::as_str).unwrap_or("").to_string(),
            asset_id: face.get("assetId").and_then(Value::as_str).unwrap_or("").to_string(),
        })
        .collect();
    Some(Arc::new(Family { faces }))
}

fn load_family_file(path: &str) -> Option<Arc<Family>> {
    if !keeping() {
        return parse_family_file(path);
    }
    let Some(stamp) = r_engine::files::stamp(Path::new(path)) else {
        return parse_family_file(path);
    };
    {
        let cache = families_cache().read().unwrap();
        if let Some((cached_stamp, family)) = cache.get(path) {
            if *cached_stamp == stamp {
                return family.clone();
            }
        }
    }
    family_flight().run((path.to_string(), stamp), || {
        {
            let cache = families_cache().read().unwrap();
            if let Some((cached_stamp, family)) = cache.get(path) {
                if *cached_stamp == stamp {
                    return family.clone();
                }
            }
        }
        let family = r_engine::alloc::long_lived(|| parse_family_file(path));
        if family.is_some() && r_engine::files::stamp(Path::new(path)) == Some(stamp) {
            r_engine::alloc::long_lived(|| {
                families_cache().write().unwrap().insert(path.to_string(), (stamp, family.clone()));
            });
        } else {
            families_cache().write().unwrap().remove(path);
        }
        family
    })
}

fn load_parsed_font(path: &str) -> Result<Arc<Font>, String> {
    let read_and_parse = || Font::parse_file(path).map(Arc::new);
    if !keeping() {
        return read_and_parse();
    }
    let Some(stamp) = r_engine::files::stamp(Path::new(path)) else {
        return read_and_parse();
    };
    {
        let cache = parsed_fonts_cache().read().unwrap();
        if let Some((cached_stamp, result)) = cache.get(path) {
            if *cached_stamp == stamp {
                return result.clone();
            }
        }
    }
    font_flight().run((path.to_string(), stamp), || {
        {
            let cache = parsed_fonts_cache().read().unwrap();
            if let Some((cached_stamp, result)) = cache.get(path) {
                if *cached_stamp == stamp {
                    return result.clone();
                }
            }
        }
        let result = r_engine::alloc::long_lived(read_and_parse);
        if result.is_ok() && r_engine::files::stamp(Path::new(path)) == Some(stamp) {
            r_engine::alloc::long_lived(|| {
                parsed_fonts_cache().write().unwrap().insert(path.to_string(), (stamp, result.clone()));
            });
        } else {
            parsed_fonts_cache().write().unwrap().remove(path);
        }
        result
    })
}

/// The face of a family a Roblox client measures and draws a requested weight and style with (Studio 0.747, Roblox clients: all 18
/// weights and styles of the 45 family files a client has, 810 of 810): the face asked for, else the family's Bold (700) from
/// SemiBold up or its Regular (400) below, in the style asked, else in the other style. CSS's closest weight, which r-interface used,
/// differs in 74 of the 810: SourceSansPro ExtraBold is Bold where the family has Black, Roboto ExtraLight is Regular where it
/// has Thin, and a family without the style asked takes its Regular or Bold.
fn client_face<'a>(faces: &'a [FamilyFace], requested: f64, style: &str) -> Option<&'a FamilyFace> {
    let find = |weight: f64, same_style: bool| faces.iter().find(|face| face.weight == weight && (face.style == style) == same_style);
    let fallback = if requested >= 600.0 { 700.0 } else { 400.0 };
    find(requested, true).or_else(|| find(fallback, true)).or_else(|| find(fallback, false)).or_else(|| find(400.0, true)).or_else(|| find(400.0, false))
}

/// A family's faces in the order [`FontRegistry::get_face`] tries them: the one a client picks ([`client_face`]), then, for when
/// it can't be read offline, the others by style and CSS weight distance.
fn ranked<'a>(faces: &'a [FamilyFace], weight: f64, style: &str) -> Vec<&'a FamilyFace> {
    let pick = client_face(faces, weight, style);
    let mut candidates: Vec<&FamilyFace> = faces.iter().collect();
    candidates.sort_by(|a, b| {
        let picked = |face: &FamilyFace| if pick.is_some_and(|pick| std::ptr::eq(pick, face)) { 0 } else { 1 };
        let style_a = if a.style == style { 0 } else { 1 };
        let style_b = if b.style == style { 0 } else { 1 };
        picked(a).cmp(&picked(b)).then(style_a.cmp(&style_b)).then_with(|| {
            weight_distance(weight, a.weight).partial_cmp(&weight_distance(weight, b.weight)).unwrap_or(std::cmp::Ordering::Equal)
        })
    });
    candidates
}

/// CSS-style closeness of a candidate weight to the requested one.
fn weight_distance(requested: f64, candidate: f64) -> f64 {
    if candidate == requested {
        return 0.0;
    }
    if (400.0..=500.0).contains(&requested) {
        if candidate > requested && candidate <= 500.0 {
            return candidate - requested;
        } else if candidate < requested {
            return 1000.0 + (requested - candidate);
        }
        return 2000.0 + (candidate - requested);
    } else if requested < 400.0 {
        if candidate < requested {
            return requested - candidate;
        }
        return 1000.0 + (candidate - requested);
    }
    if candidate > requested {
        return candidate - requested;
    }
    1000.0 + (requested - candidate)
}

pub struct FontRegistry {
    content_root: Option<String>,
    /// Where font files are read: the Studio install's content root and version folder, or the frozen
    /// set's `studio/content` and `studio`; `assets` the cloud fonts' directory.
    font_content: Option<String>,
    font_version: Option<String>,
    assets: String,
    preloaded_sets: Vec<Arc<HashSet<String>>>,
    enum_faces: Arc<HashMap<String, Vec<String>>>,
    family_cache: HashMap<String, Option<Arc<Family>>>,
    parsed_cache: HashMap<String, Option<Arc<Font>>>,
    face_cache: HashMap<(String, u64, String), Option<FaceId>>,
    faces: Vec<Arc<Face>>,
    /// Each face's fallbacks by their place in [`FALLBACK_FAMILIES`]: None until text needed that one, Some(None) when it is not here
    family_fallbacks: Vec<[Option<Option<FaceId>>; FALLBACK_FAMILIES.len()]>,
    fallbacks: Option<Vec<FaceId>>,
    cloud_fallbacks: Option<Vec<FaceId>>,
    /// `Fonts.Diagnostics`: key -> message.
    pub diagnostics: BTreeMap<String, String>,
    /// `Fonts.MissingAssets`: cloud assets that were needed but are not cached: the id, or for a pinned version
    /// its content id (`rbxassetid://N&version=V`), as download.rs fetch_fonts reads them.
    pub missing_assets: BTreeSet<String>,
    /// Families no face could be read for, not even the Source Sans Pro fallback (no Studio fonts): their text
    /// has no glyphs and is not drawn (the scene's `diagnostics.unavailableFonts`).
    pub unavailable: BTreeSet<String>,
    /// Fallback fonts that could not be had here (not in the install, a cloud one not cached): said in [`Self::diagnostics`]
    /// only once a character none of the faces that are here has was laid out ([`Self::note_missing_fallbacks`])
    missing_fallbacks: Vec<String>,
}

impl FontRegistry {
    /// `Fonts.Preload`: indexes every local font / family file and cached cloud font (file contents
    /// are read on first use), and reads the Enum.Font faces (r_engine::data::FONT_ENUMS).
    pub fn new(paths: FontPaths) -> FontRegistry {
        let content_root = paths.content_root.clone().or_else(discover_content_root);
        let font_content = match &paths.fonts {
            Some(fonts) => Some(format!("{fonts}/studio/content")),
            None => content_root.clone(),
        };
        let font_version = font_content.as_deref().and_then(version_root);
        let assets = format!("{}/assets", paths.fonts.as_ref().unwrap_or(&paths.cache));
        let mut registry = FontRegistry {
            content_root,
            font_content,
            font_version,
            assets,
            preloaded_sets: Vec::with_capacity(3),
            enum_faces: enum_faces(),
            family_cache: HashMap::new(),
            parsed_cache: HashMap::new(),
            face_cache: HashMap::new(),
            faces: Vec::new(),
            family_fallbacks: Vec::new(),
            fallbacks: None,
            cloud_fallbacks: None,
            diagnostics: BTreeMap::new(),
            missing_assets: BTreeSet::new(),
            unavailable: BTreeSet::new(),
            missing_fallbacks: Vec::new(),
        };
        registry.preload();
        registry
    }

    fn has_preloaded(&self, path: &str) -> bool {
        self.preloaded_sets.iter().any(|set| set.contains(path))
    }

    fn preload(&mut self) {
        if let Some(content) = &self.font_content {
            self.preloaded_sets.push(preload_font_dir(&format!("{content}/fonts"), true, false));
        }
        if let Some(version) = &self.font_version {
            self.preloaded_sets.push(preload_font_dir(&format!("{version}/ExtraContent/LuaPackages/Packages/_Index/BuilderIcons"), true, false));
        }
        self.preloaded_sets.push(preload_font_dir(&self.assets, false, true));
    }

    pub fn content_root(&self) -> Option<&str> {
        self.content_root.as_deref()
    }

    #[inline]
    pub fn face(&self, id: FaceId) -> &Arc<Face> {
        &self.faces[id as usize]
    }

    /// `Fonts.EnumFace`: family, weight and style of an Enum.Font name.
    pub fn enum_face(&self, name: &str) -> Option<(String, f64, String)> {
        let face = self.enum_faces.get(name).or_else(|| {
            // Legacy names such as Montserrat (Gotham) are accepted too, though GetEnumItems omits them.
            let reflection = r_engine::Reflection::shared().ok()?;
            let item = *reflection.enum_by_name("Font")?.by_name.get(name)?;
            self.enum_faces.get(&*reflection.enum_items[item as usize].name)
        })?;
        let family = face.first().cloned().unwrap_or_default();
        let weight = face.get(1).and_then(|weight| weight_name(weight)).unwrap_or(400.0);
        let style = face.get(2).map(|style| style.as_str()).unwrap_or("Normal").to_ascii_lowercase();
        Some((family, weight, style))
    }

    /// A bare rich-text family names a file. The client ignores case but keeps spaces.
    pub fn family_uri(&self, name: &str) -> String {
        let relative = format!("fonts/families/{name}.json");
        if let (Some(content), Some(files)) = (&self.font_content, self.preloaded_sets.first()) {
            let path = format!("{content}/{relative}");
            if !files.contains(&path)
                && let Some(file) = files.iter().find(|file| file.eq_ignore_ascii_case(&path))
            {
                return format!("rbxasset://{}", &file[content.len() + 1..]);
            }
        }
        format!("rbxasset://{relative}")
    }

    /// `Fonts.ResolveUri`: local path of an rbxasset:// or rbxassetid:// URI.
    pub fn resolve_uri(&mut self, uri: &str) -> Option<String> {
        if let Some(relative) = uri.strip_prefix("rbxasset://") {
            if relative.is_empty() {
                return None;
            }
            let content = self.font_content.as_ref()?;
            let candidate = format!("{content}/{relative}");
            if self.has_preloaded(&candidate) {
                return Some(candidate);
            }
            if let Some(version) = &self.font_version {
                let extra = format!("{version}/ExtraContent/{relative}");
                if self.has_preloaded(&extra) {
                    return Some(extra);
                }
            }
            return None;
        }
        let asset = font_asset(uri)?;
        let key = asset.key();
        for extension in [".ttf", ".otf", ".ttc", ".json"] {
            let candidate = format!("{}/{key}{extension}", self.assets);
            if self.has_preloaded(&candidate) {
                return Some(candidate);
            }
        }
        self.missing_assets.insert(match asset.version() {
            None => asset.id().to_string(),
            Some(_) => asset.uri(),
        });
        None
    }

    fn load_family(&mut self, uri: &str) -> Option<Arc<Family>> {
        if let Some(cached) = self.family_cache.get(uri) {
            return cached.clone();
        }
        let target = FAMILY_REDIRECTS.iter().find(|(from, _)| *from == uri).map(|(_, to)| *to).unwrap_or(uri);
        let family = self.resolve_uri(target).and_then(|path| load_family_file(&path));
        if family.is_none() {
            self.diagnostics.insert(
                uri.to_string(),
                format!("font family {uri} is not available offline (fetch it with r-interface fetch); using Source Sans Pro metrics"),
            );
        }
        self.family_cache.insert(uri.to_string(), family.clone());
        family
    }

    /// `Fonts.LoadFile`: the parsed font at a resolved path (cached, failures included).
    pub fn load_file(&mut self, path: &str) -> Option<Arc<Font>> {
        if let Some(cached) = self.parsed_cache.get(path) {
            return cached.clone();
        }
        let font = match load_parsed_font(path) {
            Ok(font) => Some(font),
            Err(message) => {
                self.diagnostics.insert(path.to_string(), message);
                None
            }
        };
        self.parsed_cache.insert(path.to_string(), font.clone());
        font
    }

    /// `drawn`: the weight and style the font has; `asked`: those the text wants.
    fn add_face(&mut self, path: String, font: Arc<Font>, drawn: (f64, &str), asked: (f64, &str), family: &str, substituted: bool) -> FaceId {
        let id = self.faces.len() as FaceId;
        let (weight, style) = (drawn.0, drawn.1.to_string());
        self.faces.push(Arc::new(Face { id, path: path.into(), font, weight, style, family: family.to_string(), substituted, asked: (asked.0, asked.1.to_string()) }));
        self.family_fallbacks.push([None; FALLBACK_FAMILIES.len()]);
        id
    }

    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn register_test_face(&mut self, family: &str) -> FaceId {
        let path = crate::test_dirs::test_font().expect("the label needs a TrueType font: set R_INTERFACE_TEST_FONT");
        let font = self.load_file(&path).unwrap();
        let face = self.add_face(path, font, (400.0, "normal"), (400.0, "normal"), family, false);
        self.face_cache.insert((family.into(), 400.0_f64.to_bits(), "normal".into()), Some(face));
        face
    }

    /// `Fonts.GetFace`: the face of a family a client picks ([`client_face`]), else Source Sans Pro Regular; None, with the
    /// family in [`Self::unavailable`], when neither can be read.
    pub fn get_face(&mut self, family: &str, weight: f64, style: &str) -> Option<FaceId> {
        let key = (family.to_string(), weight.to_bits(), style.to_string());
        if let Some(cached) = self.face_cache.get(&key) {
            return *cached;
        }
        let mut result = None;
        if let Some(data) = self.load_family(family) {
            let candidates = ranked(&data.faces, weight, style);
            for (index, candidate) in candidates.iter().enumerate() {
                let Some(path) = self.resolve_uri(&candidate.asset_id) else {
                    continue;
                };
                let Some(font) = self.load_file(&path) else {
                    continue;
                };
                let first = candidates[0];
                let substituted = index > 0 && (candidate.weight != first.weight || candidate.style != first.style);
                if substituted {
                    self.diagnostics.insert(
                        format!("{family}|{weight}|{style}"),
                        format!("{family} {} is not cached offline; measured with {}", first.name, candidate.name),
                    );
                }
                result = Some(self.add_face(path, font, (candidate.weight, &candidate.style), (weight, style), family, substituted));
                break;
            }
        }
        if result.is_none()
            && let Some(path) = self.resolve_uri("rbxasset://fonts/SourceSansPro-Regular.ttf")
            && let Some(font) = self.load_file(&path)
        {
            result = Some(self.add_face(path, font, (400.0, "normal"), (weight, style), family, true));
        }
        if result.is_none() {
            // (in the place of load_family's "using Source Sans Pro metrics": there is no Source Sans Pro either)
            let reason = match &self.font_content {
                None => "no Roblox Studio fonts were found (install Studio, or set R_INTERFACE_ROBLOX_CONTENT to a Studio content folder)".to_string(),
                Some(content) => format!("{content}/fonts/SourceSansPro-Regular.ttf can't be read"),
            };
            self.diagnostics.insert(family.to_string(), format!("text in {family} is not drawn: no face of it and no Source Sans Pro fallback is available; {reason}"));
            self.unavailable.insert(family.to_string());
        }
        self.face_cache.insert(key, result);
        result
    }

    fn fallback_faces(&mut self, files: &[&str]) -> Vec<FaceId> {
        let mut result = Vec::new();
        for uri in files {
            let Some(path) = self.resolve_uri(uri) else {
                self.fallback_missing(uri);
                continue;
            };
            let Some(font) = self.load_file(&path) else {
                continue;
            };
            result.push(self.add_face(path, font, (400.0, "normal"), (400.0, "normal"), uri, false));
        }
        result
    }

    fn fallback_missing(&mut self, uri: &str) {
        if !self.missing_fallbacks.iter().any(|missing| missing == uri) {
            self.missing_fallbacks.push(uri.to_string());
        }
    }

    /// The first of `face`'s fallbacks whose font `has` what `face` lacks, the cloud one left out ([`Self::cloud_fallback`]). A
    /// family's face is looked up only when the ones before it lack the character: some are cloud fonts, which no other text needs.
    pub fn fallback(&mut self, face: FaceId, has: impl Fn(&Font) -> bool) -> Option<FaceId> {
        for (place, family) in FALLBACK_FAMILIES.iter().enumerate() {
            let known = self.family_fallbacks[face as usize][place];
            let found = known.unwrap_or_else(|| self.family_fallback(face, family));
            self.family_fallbacks[face as usize][place] = Some(found);
            if let Some(id) = found.filter(|&id| has(&self.face(id).font)) {
                return Some(id);
            }
        }
        if self.fallbacks.is_none() {
            self.fallbacks = Some(self.fallback_faces(&FALLBACK_FILES));
        }
        self.fallbacks.iter().flatten().copied().find(|&id| has(&self.face(id).font))
    }

    fn family_fallback(&mut self, face: FaceId, family: &str) -> Option<FaceId> {
        if self.resolve_uri(family).is_none() {
            self.fallback_missing(family);
            return None;
        }
        let (weight, style) = self.face(face).asked.clone();
        self.get_face(family, weight, &style)
    }

    /// Says each fallback font this machine lacks in [`Self::diagnostics`]: a character the text's face and the fallbacks that
    /// are here all lack was laid out, so a fallback that is not here may have drawn it, and text it would draw is measured
    /// without it (a check of Studio's values then names it, tools/studio-recordings run.mjs missingFonts, and does not score
    /// the scene: a fresh offline state measured ui-text/text-unicode 168 of 183 where online gives 178, with no font named).
    /// Text the faces that are here draw says nothing, though a fallback file is missing.
    pub fn note_missing_fallbacks(&mut self) {
        for uri in &self.missing_fallbacks {
            self.diagnostics.entry(uri.clone()).or_insert_with(|| format!("fallback font {uri} is not available offline (fetch it with r-interface fetch); text it would draw is measured without it"));
        }
    }

    /// `Fonts.CloudFallbacks`: only resolved when no local fallback has a glyph.
    pub fn cloud_fallback(&mut self, has: impl Fn(&Font) -> bool) -> Option<FaceId> {
        if self.cloud_fallbacks.is_none() {
            self.cloud_fallbacks = Some(self.fallback_faces(&CLOUD_FALLBACK_FILES));
        }
        self.cloud_fallbacks.iter().flatten().copied().find(|&id| has(&self.face(id).font))
    }
}

/// The cloud asset a family or face URI names, read as an image's is (resolve.rs asset_ref):
/// `rbxassetid://N`, `rbxassetid://N&version=V` (that version, cached as `<id>-v<version>`) and
/// `roblox.com/asset/?id=N`. A bare id names no font, nor does a spelling a Roblox client loads nothing for.
fn font_asset(uri: &str) -> Option<AssetRef> {
    if uri.trim().bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    crate::resolve::asset_ref(uri)?.ok()
}

#[cfg(test)]
mod tests {
    use super::super::opentype::Script;
    use super::*;

    #[test]
    fn a_bare_family_ignores_case_but_keeps_spaces() {
        let mut fonts = FontRegistry::new(FontPaths { cache: "example".into(), content_root: Some("example".into()), fonts: None });
        fonts.preloaded_sets[0] = Arc::new(HashSet::from(["example/fonts/families/IndieFlower.json".into()]));
        assert_eq!(fonts.family_uri("indieflower"), "rbxasset://fonts/families/IndieFlower.json");
        assert_eq!(fonts.family_uri("Indie Flower"), "rbxasset://fonts/families/Indie Flower.json");
    }

    /// A font that kept only its layout tables shapes as the whole file does, on the test font and on every font of an
    /// installed Studio: each default and optional feature, kerning, and the texts HarfBuzz shapes, which read the file again.
    /// (Here and not in opentype.rs: tests/text compiles that file without the rest of the crate.)
    #[test]
    fn a_font_with_only_its_layout_tables_shapes_as_the_whole_file() {
        let mut files: Vec<std::path::PathBuf> = crate::test_dirs::test_font().into_iter().map(Into::into).collect();
        if let Some(found) = crate::studio::content_folder() {
            files.extend(std::fs::read_dir(found.content.join("fonts")).into_iter().flatten().flatten().map(|entry| entry.path()));
        }
        let texts = [
            "AVATAR To. Wave office fjord affluent 1/2 0123456789 (To) \"Ty\" L'Y r. P,",
            "e\u{301}a\u{308} x\u{302}\u{303} \u{645}\u{631}\u{62D}\u{628}\u{627} \u{939}\u{93F}\u{928}\u{94D}\u{926}\u{940}",
            "\u{416}\u{443}\u{43A} \u{391}\u{3A5} \u{4F60}\u{597D} \u{D55C} \u{E01}\u{E33} \u{1F600}\u{1F3FD}",
        ];
        let extras: [Option<&[&str]>; 3] = [None, Some(&["smcp", "tnum", "ss01"]), Some(&["zero", "frac", "onum"])];
        let mut compared = 0;
        for file in files {
            let name = file.to_string_lossy();
            let Ok(whole) = std::fs::read(&file).map_err(|error| error.to_string()).and_then(|bytes| Font::parse(bytes, &name)) else { continue };
            let mut kept = Font::parse(std::fs::read(&file).unwrap(), &name).unwrap();
            kept.keep_layout_tables(&name);
            assert!(kept.file.is_some() && kept.data.len() < whole.data.len(), "{name} was kept whole");
            for text in texts {
                let codes: Vec<(u32, u32)> = text.chars().enumerate().map(|(index, c)| (c as u32, index as u32)).collect();
                for (extra, script) in extras.into_iter().flat_map(|extra| [Script::Latin, Script::Greek, Script::Cyrillic].map(|script| (extra, script))) {
                    assert_eq!(format!("{:?}", kept.shape(&codes, extra, script)), format!("{:?}", whole.shape(&codes, extra, script)), "{name} {text} {script:?}");
                }
            }
            assert_eq!(kept.sha256(), whole.sha256(), "{name}");
            compared += 1;
        }
        assert!(compared > 0, "no font to compare: set R_INTERFACE_TEST_FONT");
    }

    /// A fallback font this machine lacks is said once text needed a character the faces that are here lack, and not before
    /// ([`FontRegistry::note_missing_fallbacks`])
    #[test]
    fn a_fallback_font_this_machine_lacks_is_said_once_text_needed_it() {
        let empty = std::env::temp_dir().join(format!("r-interface-fallback-diag-{}", std::process::id()));
        std::fs::create_dir_all(&empty).unwrap();
        let root = empty.to_string_lossy().into_owned();
        let mut fonts = FontRegistry::new(FontPaths { cache: root.clone(), content_root: Some(root.clone()), fonts: Some(root.clone()) });
        let label = fonts.register_test_face("own");
        assert_eq!(fonts.fallback(label, |_| true), None);
        assert_eq!(fonts.cloud_fallback(|_| true), None);
        assert!(fonts.diagnostics.is_empty(), "nothing said before text needed a fallback: {:?}", fonts.diagnostics);
        fonts.note_missing_fallbacks();
        assert!(fonts.diagnostics.get(CLOUD_FALLBACK_FILES[0]).is_some_and(|message| message.contains("is not available offline")), "{:?}", fonts.diagnostics);
        for uri in FALLBACK_FAMILIES.into_iter().chain(FALLBACK_FILES) {
            assert!(fonts.diagnostics.contains_key(uri), "{uri}: {:?}", fonts.diagnostics);
        }
        let _ = std::fs::remove_dir_all(&empty);
    }

    /// The face a Roblox client measures a weight and style with (Studio 0.747, Roblox clients, 2026-12-03: the face each of the 810
    /// weights and styles of the 45 family files a client has measures as): the one asked for, else Bold from SemiBold up and
    /// Regular below, in the style asked, else in the other. The families' own face lists (content/fonts/families).
    #[test]
    fn a_weight_a_family_lacks_is_its_bold_or_regular() {
        let family = |faces: &[(f64, &str)]| -> Vec<FamilyFace> {
            faces.iter().map(|&(weight, style)| FamilyFace { name: String::new(), weight, style: style.into(), asset_id: String::new() }).collect()
        };
        let pick = |faces: &[FamilyFace], weight: f64, style: &str| {
            let first = ranked(faces, weight, style)[0];
            (first.weight, first.style.clone())
        };
        let source_sans = family(&[
            (200.0, "normal"), (200.0, "italic"), (300.0, "normal"), (300.0, "italic"), (400.0, "normal"), (400.0, "italic"),
            (600.0, "normal"), (600.0, "italic"), (700.0, "normal"), (700.0, "italic"), (900.0, "normal"), (900.0, "italic"),
        ]);
        assert_eq!(pick(&source_sans, 800.0, "normal"), (700.0, "normal".into()), "ExtraBold: Bold, not Black");
        assert_eq!(pick(&source_sans, 100.0, "normal"), (400.0, "normal".into()), "Thin: Regular, not ExtraLight");
        assert_eq!(pick(&source_sans, 500.0, "italic"), (400.0, "italic".into()));
        assert_eq!(pick(&source_sans, 900.0, "italic"), (900.0, "italic".into()));
        let roboto = family(&[
            (100.0, "normal"), (100.0, "italic"), (300.0, "normal"), (300.0, "italic"), (400.0, "normal"), (400.0, "italic"),
            (500.0, "normal"), (500.0, "italic"), (700.0, "normal"), (700.0, "italic"), (900.0, "normal"), (900.0, "italic"),
        ]);
        assert_eq!(pick(&roboto, 200.0, "normal"), (400.0, "normal".into()), "ExtraLight: Regular, not Thin or Light");
        assert_eq!(pick(&roboto, 600.0, "normal"), (700.0, "normal".into()));
        let grenze = family(&[(100.0, "normal"), (200.0, "normal"), (300.0, "normal"), (400.0, "normal"), (500.0, "normal"), (600.0, "normal"), (700.0, "normal"), (800.0, "normal"), (900.0, "normal")]);
        assert_eq!(pick(&grenze, 600.0, "italic"), (700.0, "normal".into()), "no italic: Bold, not SemiBold");
        assert_eq!(pick(&grenze, 100.0, "italic"), (400.0, "normal".into()), "no italic: Regular, not Thin");
        assert_eq!(pick(&grenze, 600.0, "normal"), (600.0, "normal".into()));
        let builder_sans = family(&[(100.0, "normal"), (300.0, "normal"), (400.0, "normal"), (500.0, "normal"), (600.0, "normal"), (700.0, "normal"), (800.0, "normal")]);
        assert_eq!(pick(&builder_sans, 800.0, "italic"), (700.0, "normal".into()), "no italic: Bold, though the family has ExtraBold");
    }

    /// A pinned family or face is its own cache file, and a missing one is reported as the content id
    /// download.rs fetch_fonts downloads
    #[test]
    fn cloud_fonts_are_found_by_id_and_version() {
        let cache = std::env::temp_dir().join(format!("r-interface-font-versions-{}", std::process::id()));
        let assets = cache.join("assets");
        let _ = std::fs::remove_dir_all(&cache);
        std::fs::create_dir_all(&assets).unwrap();
        for name in ["5.json", "5-v2.json", "6-v3.ttf"] {
            std::fs::write(assets.join(name), "{}").unwrap();
        }
        let cache_dir = cache.to_string_lossy().replace('\\', "/");
        let mut fonts = FontRegistry::new(FontPaths { cache: cache_dir.clone(), content_root: None, fonts: None });
        let file = |name: &str| Some(format!("{cache_dir}/assets/{name}"));
        assert_eq!(fonts.resolve_uri("rbxassetid://5"), file("5.json"));
        assert_eq!(fonts.resolve_uri("rbxassetid://5&version=2"), file("5-v2.json"));
        assert_eq!(fonts.resolve_uri("rbxassetid://5&Version=02&x=y"), file("5-v2.json"));
        assert_eq!(fonts.resolve_uri("http://www.roblox.com/asset/?id=5&version=2"), file("5-v2.json"));
        assert_eq!(fonts.resolve_uri("rbxassetid://6&version=3"), file("6-v3.ttf"));
        assert_eq!(fonts.resolve_uri("rbxassetid://6"), None);
        assert_eq!(fonts.resolve_uri("rbxassetid://5&version=4"), None);
        assert_eq!(fonts.resolve_uri("rbxassetid://5?version=2"), None, "a Roblox client loads nothing for it");
        assert_eq!(fonts.resolve_uri("5"), None, "a bare id is no font");
        assert_eq!(fonts.missing_assets.iter().map(String::as_str).collect::<Vec<_>>(), ["6", "rbxassetid://5&version=4"]);
        let _ = std::fs::remove_dir_all(&cache);
    }

    #[test]
    fn font_caches_invalidate_when_files_change_and_do_not_cache_bad_family_json() {
        let dir = crate::test_dirs::unique("r-interface-font-cache-inv");
        std::fs::create_dir_all(&dir).unwrap();
        let dir_str = normalize(&dir.to_string_lossy());
        let fam = dir.join("Custom.json");
        let fam_str = normalize(&fam.to_string_lossy());

        let before = preload_font_dir(&dir_str, false, false);
        assert!(before.is_empty());

        // Write invalid family JSON of length 11, then replace with valid JSON immediately.
        std::fs::write(&fam, "{not json!}").unwrap();
        assert!(load_family_file(&fam_str).is_none());
        std::fs::write(&fam, r#"{"faces":[{"name":"Regular","weight":400,"style":"Normal","assetId":"rbxasset://fonts/A.ttf"}]}"#).unwrap();
        let loaded = load_family_file(&fam_str).expect("valid family JSON after failed parse must load");
        assert_eq!(loaded.faces.len(), 1);
        assert_eq!(loaded.faces[0].name, "Regular");

        // Directory cache notices the added file on stamp change.
        let after = preload_font_dir(&dir_str, false, false);
        assert!(after.contains(&fam_str), "directory listing must include newly added font file");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
