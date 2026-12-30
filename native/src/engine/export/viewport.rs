//! A content-addressed 3D snapshot. The 3D helper reconstructs its DOM and r-object draws it; the
//! resulting transparent texture takes the same clipping, tint and compositing path as every other image.
use super::*;
use rbx_dom_weak::types::Variant;
use sha2::{Digest, Sha256};

/// Unmodeled properties ROR reads; the rest (physics and mesh blobs) would only grow every snapshot
/// and its digest.
const FORWARDED_UNMODELED: &[&str] = &["InitialSize"];
/// The same of a solid (a PartOperation), whose mesh is no property of the engine's: the asset that holds it
const FORWARDED_OF_SOLIDS: &[&str] = &["AssetId", "Content"];
/// A solid's mesh in the model itself, under the names a file or the operation that made it gives it, the first that has any:
/// the snapshot holds it as MeshData, which r-object reads each of them from
const SOLID_MESHES: &[&str] = &["MeshData", "MeshData2", "SolidMeshHolder", "REngineMesh"];

/// Where a ViewportFrame keeps the view it draws its world through. The snapshot's `camera` is the view it is drawn with, this one or its
/// CurrentCamera's, so its instances leave these two out: that the frame stores them doesn't change the digest.
const KEPT_VIEW: &[&str] = &["CameraCFrame", "CameraFieldOfView"];

/// A solid's mesh data, if it holds any itself
fn solid_mesh(unmodeled: &crate::engine::project::Unmodeled) -> Option<Variant> {
    SOLID_MESHES.iter().find_map(|wanted| {
        let (_, held) = unmodeled.iter().find(|(name, _)| name == wanted)?;
        let bytes: &[u8] = match &held {
            Variant::BinaryString(bytes) => bytes.as_ref(),
            Variant::SharedString(bytes) => bytes.data(),
            Variant::NetAssetRef(bytes) => bytes.data(),
            _ => return None,
        };
        (!bytes.is_empty()).then(|| Variant::BinaryString(bytes.to_vec().into()))
    })
}

fn value(ctx: &Ctx, value: &Value) -> Option<Variant> {
    Some(match value {
        Value::Bool(v) => Variant::Bool(*v),
        Value::Number(v) => Variant::Float64(*v),
        Value::String(v) => Variant::String(v.to_string()),
        Value::EnumItem(v) => Variant::Enum(rbx_dom_weak::types::Enum::from_u32(ctx.reflection.enum_item_info(*v).value as u32)),
        Value::Vector3(v) => Variant::Vector3(*v),
        Value::Vector2(v) => Variant::Vector2(*v),
        Value::Color3(v) => Variant::Color3(*v),
        Value::NumberRange(v) => Variant::NumberRange(*v),
        Value::NumberSequence(v) => Variant::NumberSequence((**v).clone()),
        Value::ColorSequence(v) => Variant::ColorSequence((**v).clone()),
        Value::Content(v) => Variant::ContentId(v.uri().map(ToString::to_string).unwrap_or_default().into()),
        Value::Dom(v) => (**v).clone(),
        _ => return None,
    })
}

/// One object of a snapshot, its maps moved in: `json!` copies an object it is given, and the snapshot of an animated world
/// (each of its instances' properties, then the list of them) is made again every frame. `R_INTERFACE_VIEWPORT_MOVE=0`
/// copies it as before (the same JSON, the slower way).
fn snapshot_object(object: Map<String, Json>) -> Json {
    static MOVE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *MOVE.get_or_init(|| std::env::var("R_INTERFACE_VIEWPORT_MOVE").map_or(true, |value| value != "0")) {
        Json::Object(object)
    } else {
        serde_json::to_value(&object).unwrap_or(Json::Null)
    }
}

/// A world's instance as a snapshot last wrote it ([`InstanceCache`]): what its entry was made from, the entry, its JSON
struct Cached {
    serial: u32,
    version: u32,
    /// r-engine's count of writes of its stored properties (Instance::props_written): moves with every write, also one
    /// that is no change to scripts and leaves `version` (a default stored where nothing was, an equal string)
    written: u16,
    parent: u32,
    /// Each Instance-valued property's target serial (None: the target is gone), in property order
    references: Vec<Option<u32>>,
    entry: Json,
    bytes: Vec<u8>,
    /// The snapshot that last wrote it ([`InstanceCache::snapshots`])
    seen: u64,
}

/// A retained session's snapshots' instances, each made and serialized once until it changes
/// (`R_INTERFACE_VIEWPORT_INSTANCE_CACHE=0`: made anew every snapshot; a one-shot export has none). An animated world (a character posing in a ViewportFrame) is snapshotted every frame, but only some of
/// its instances change: the others' entries and their JSON are reused, and the snapshot's JSON (the digest's input) is
/// put together from the instances' JSON, byte for byte what serializing the whole snapshot gives. An entry is reused
/// while its instance is the same one (serial), with the same own version (what scripts see change) and the same count of
/// writes of its stored properties (r-engine's Instance::props_written, which every write moves), the same parent, and the
/// same targets of its references (a destroyed target drops out).
#[derive(Default)]
pub(super) struct InstanceCache {
    cached: rustc_hash::FxHashMap<InstanceId, Cached>,
    snapshots: u64,
}

/// Snapshots or reused entries [`verify_instances`] found different from their instances made anew
static MISMATCHES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn mismatch(what: std::fmt::Arguments) {
    if MISMATCHES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 20 {
        eprintln!("r-interface: viewport snapshot cache: {what}");
    }
}

/// `R_INTERFACE_VIEWPORT_INSTANCE_VERIFY=1`: each snapshot put together from its instances' JSON is checked against the
/// whole serialized again, and a difference is printed
fn verify_instances() -> bool {
    #[cfg(any(test, feature = "test-support"))]
    if VERIFY_IN_TEST.with(std::cell::Cell::get) {
        return true;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("R_INTERFACE_VIEWPORT_INSTANCE_VERIFY").is_ok_and(|value| value == "1"))
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// A test's [`verify_instances`]
    pub static VERIFY_IN_TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Entries a retained session made (not reused) on this thread, for a test
    pub static BUILT_IN_TEST: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// [`MISMATCHES`] so far (a test's check)
#[cfg(any(test, feature = "test-support"))]
pub fn mismatches() -> u64 {
    MISMATCHES.load(std::sync::atomic::Ordering::Relaxed)
}

fn instance_cache_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("R_INTERFACE_VIEWPORT_INSTANCE_CACHE").map_or(true, |value| value != "0"))
}

/// The targets of `current`'s Instance-valued properties, as its entry's references read them
fn reference_targets(ctx: &Ctx, current: InstanceId) -> Vec<Option<u32>> {
    ctx.state.dom.at(current).props().iter().filter_map(|(_, property)| match property {
        Value::Instance(target) => Some(ctx.state.dom.get(*target).map(|target| target.serial)),
        _ => None,
    }).collect()
}

/// One snapshot's instances, in order: their entries, and their JSON joined as the array's items
struct SnapshotInstances {
    bytes: Vec<u8>,
    count: usize,
}

impl SnapshotInstances {
    fn push(&mut self, bytes: &[u8]) {
        if self.count > 0 {
            self.bytes.push(b',');
        }
        self.bytes.extend_from_slice(bytes);
        self.count += 1;
    }

    /// `current`'s entry, from the cache while it holds ([`InstanceCache`])
    fn entry(&mut self, cache: &mut InstanceCache, ctx: &Ctx, current: InstanceId, parent: u32) -> Json {
        let instance = ctx.state.dom.at(current);
        let references = reference_targets(ctx, current);
        let snapshot = cache.snapshots;
        if let Some(cached) = cache.cached.get_mut(&current)
            && cached.serial == instance.serial
            && cached.version == instance.version
            && cached.written == instance.props_written()
            && cached.parent == parent
            && cached.references == references
        {
            cached.seen = snapshot;
            if verify_instances() {
                let fresh = snapshot_object(instance_entry(ctx, current, parent));
                if fresh != cached.entry || serde_json::to_vec(&fresh).unwrap() != cached.bytes {
                    let differing = |key: &str| {
                        let (new, old) = (fresh[key].as_object(), cached.entry[key].as_object());
                        let names: std::collections::BTreeSet<&String> = new.into_iter().chain(old).flat_map(|map| map.keys()).collect();
                        names.into_iter().filter(|name| new.and_then(|map| map.get(*name)) != old.and_then(|map| map.get(*name))).cloned().collect::<Vec<_>>().join(",")
                    };
                    mismatch(format_args!(
                        "{} {} (serial {}, version {}, written {}) reused but changed: properties [{}] references [{}] name {}",
                        ctx.class_name(current),
                        instance.name,
                        instance.serial,
                        instance.version,
                        instance.props_written(),
                        differing("properties"),
                        differing("references"),
                        fresh["name"] != cached.entry["name"],
                    ));
                }
            }
            self.push(&cached.bytes);
            return cached.entry.clone();
        }
        #[cfg(any(test, feature = "test-support"))]
        BUILT_IN_TEST.with(|built| built.set(built.get() + 1));
        let entry = snapshot_object(instance_entry(ctx, current, parent));
        let bytes = serde_json::to_vec(&entry).unwrap();
        self.push(&bytes);
        cache.cached.insert(current, Cached { serial: instance.serial, version: instance.version, written: instance.props_written(), parent, references, entry: entry.clone(), bytes, seen: snapshot });
        entry
    }
}

/// The compact JSON of `descriptor` (an object) with `instances` as its "instances" array: what serde_json::to_vec writes
/// of the whole, key by key in the map's own order
fn descriptor_bytes(descriptor: &Map<String, Json>, instances: &SnapshotInstances) -> Vec<u8> {
    let mut out = Vec::with_capacity(instances.bytes.len() + 512);
    out.push(b'{');
    for (index, (key, value)) in descriptor.iter().enumerate() {
        if index > 0 {
            out.push(b',');
        }
        serde_json::to_writer(&mut out, key).unwrap();
        out.push(b':');
        if key == "instances" {
            out.push(b'[');
            out.extend_from_slice(&instances.bytes);
            out.push(b']');
        } else {
            serde_json::to_writer(&mut out, value).unwrap();
        }
    }
    out.push(b'}');
    out
}

/// One instance of a snapshot (its serial, parent's serial, class, name, properties and references), as a map. The ViewportFrame itself is the
/// one whose `parent` is 0; the view it keeps is left out ([`KEPT_VIEW`]).
fn instance_entry(ctx: &Ctx, current: InstanceId, parent: u32) -> Map<String, Json> {
    let instance = ctx.state.dom.at(current);
    let mut properties = Map::new();
    let mut references = Map::new();
    for (name, property) in instance.props().iter() {
        let name = ctx.reflection.name(name);
        if parent == 0 && KEPT_VIEW.contains(&name) {
            continue;
        }
        if let Value::Instance(target) = property {
            if let Some(target) = ctx.state.dom.get(*target) {
                references.insert(name.into(), json!(target.serial));
            }
        } else if let Some(property) = value(ctx, property) {
            properties.insert(name.into(), serde_json::to_value(property).unwrap_or(Json::Null));
        }
    }
    // What the model file held that the engine does not model. Without a MeshPart's InitialSize,
    // r-object draws the mesh at its native size, so Size (ScaleTo, accessory sizing) is ignored and
    // a scaled model shows oversized parts.
    if let Some(unmodeled) = &instance.cold().unmodeled {
        let solid = ctx.reflection.is_a(instance.class, "PartOperation");
        if solid && let Some(mesh) = solid_mesh(unmodeled) {
            properties.insert("MeshData".into(), serde_json::to_value(mesh).unwrap_or(Json::Null));
        }
        for (name, property) in unmodeled.iter() {
            if (FORWARDED_UNMODELED.contains(&name) || (solid && FORWARDED_OF_SOLIDS.contains(&name))) && !properties.contains_key(name) {
                properties.insert(name.into(), serde_json::to_value(property).unwrap_or(Json::Null));
            }
        }
    }
    let mut entry = Map::new();
    entry.insert("id".into(), Json::from(instance.serial));
    entry.insert("parent".into(), Json::from(parent));
    entry.insert("class".into(), Json::from(ctx.class_name(current)));
    entry.insert("name".into(), Json::from(instance.name.to_string()));
    entry.insert("properties".into(), Json::Object(properties));
    entry.insert("references".into(), Json::Object(references));
    entry
}

/// Whether ViewportFrame `id` has a Sky of its own (a direct child)
pub(super) fn has_sky(ctx: &Ctx, id: InstanceId) -> bool {
    ctx.state.dom.at(id).children.iter().any(|&child| ctx.class_name(child) == "Sky")
}

/// The SkyboxOrientation (degrees) of the Sky directly under the game's Lighting: the last one's, 0 without one. The
/// game's whatever the frame's topmost ancestor is: a GUI can be drawn before it is parented into it
fn lighting_sky_orientation(ctx: &Ctx) -> [f32; 3] {
    let children = |id: InstanceId| ctx.state.dom.at(id).children.iter().copied();
    ctx.state
        .collection
        .game
        .and_then(|game| children(game).find(|&child| ctx.class_name(child) == "Lighting"))
        .and_then(|lighting| children(lighting).rfind(|&child| ctx.class_name(child) == "Sky"))
        .and_then(|sky| ctx.get_opt(sky, ctx.reflection.name_id("SkyboxOrientation")))
        .and_then(|value| match value {
            Value::Vector3(v) => Some([v.x, v.y, v.z]),
            _ => None,
        })
        .filter(|angles| angles.iter().all(|angle| angle.is_finite()))
        .unwrap_or([0.0; 3])
}

/// The field of view in degrees that a ViewportFrame's CameraFieldOfView holds, None for 0. Files hold radians, as Studio writes them.
/// The recordings of r-engine 0.37.0 and older hold degrees, and 0 for a frame without a CurrentCamera: a Camera takes 1 to 120 degrees,
/// and 120 are 2.0944 radians, so a value above that is one of theirs. Their views of 1 to 2.0944 degrees can't be told apart and are read
/// as radians. r-object has the same rule for the frames it draws itself (`nonfinite::viewport_field_of_view`): a change here is one there.
fn kept_field_of_view(value: f64) -> Option<f64> {
    let degrees = if value > 2.0944 { value } else { value.to_degrees() };
    (value > 0.0).then(|| degrees.clamp(1.0, 120.0))
}

pub(super) fn export(ctx: &Ctx, out: &mut Export, id: InstanceId, record: &Record, node: &mut Map<String, Json>) {
    let get = |id, name| ctx.get_opt(id, ctx.reflection.name_id(name));
    let camera = get(id, "CurrentCamera").and_then(Value::as_instance).filter(|id| ctx.state.dom.get(*id).is_some());
    // Without a CurrentCamera, which files don't keep, a frame shows its world through the view it keeps, and one that keeps none
    // through a new frame's: from the origin along -Z, 70 degrees. One that holds a CameraCFrame alone keeps that (the property's own
    // default here is 0, so what the frame holds is asked for)
    let own = ctx.reflection.name_id("CameraFieldOfView").and_then(|name| ctx.state.dom.at(id).props().get(name));
    let kept = own.and_then(Value::as_number).map(kept_field_of_view);
    let fov = match camera {
        Some(camera) => get(camera, "FieldOfView").and_then(Value::as_number),
        None => kept.flatten(),
    }
    .unwrap_or(70.0);
    let camera_value = match camera {
        Some(camera) => get(camera, "CFrame"),
        None => get(id, "CameraCFrame").filter(|_| kept != Some(None)),
    };
    let components = match camera_value {
        Some(Value::Dom(v)) => match v.as_ref() {
            Variant::CFrame(v) => {
                let p = v.position;
                let m = v.orientation;
                [p.x, p.y, p.z, m.x.x, m.x.y, m.x.z, m.y.x, m.y.y, m.y.z, m.z.x, m.z.y, m.z.z]
            }
            _ => [0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1.],
        },
        _ => [0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1.],
    };
    let mut instances = Vec::new();
    // The DataModel's MaterialService (another root of the snapshot): the materials the world is drawn with, which Studio
    // draws a ViewportFrame's parts with too (engine/materials.rs; Studio 0.747, fixtures/viewport-probe-materials.luau:
    // flat Plastic, grey Brick, knit Fabric in a place without Use2022Materials).
    let mut game = id;
    while let Some(parent) = ctx.state.dom.at(game).parent {
        game = parent;
    }
    let service = ctx.state.dom.at(game).children.iter().copied().find(|child| ctx.class_name(*child) == "MaterialService");
    let materials: Map<String, Json> = crate::engine::materials::service_values(ctx.state, ctx.reflection, service)
        .into_iter()
        .map(|(name, value)| (name.to_string(), serde_json::to_value(value).unwrap_or(Json::Null)))
        .collect();
    let mut cache = out.viewport_instances.as_deref_mut().filter(|_| instance_cache_enabled());
    let cache_on = cache.is_some();
    let mut joined = SnapshotInstances { bytes: Vec::new(), count: 0 };
    if let Some(cache) = cache.as_mut() {
        cache.snapshots += 1;
    }
    let mut stack = vec![(id, 0u32)];
    if let Some(service) = service {
        stack.insert(0, (service, 0));
    }
    while let Some((current, parent)) = stack.pop() {
        let instance = ctx.state.dom.at(current);
        if current != id && (ctx.reflection.is_a(instance.class, "GuiBase2d") || ctx.reflection.is_a(instance.class, "LuaSourceContainer")) {
            continue;
        }
        if Some(current) == service {
            let entry = json!({"id":instance.serial,"parent":0,"class":"MaterialService","name":"MaterialService",
                "properties":materials,"references":{}});
            if cache_on {
                joined.push(&serde_json::to_vec(&entry).unwrap());
            }
            instances.push(entry);
            stack.extend(instance.children.iter().rev().map(|child| (*child, instance.serial)));
            continue;
        }
        if let Some(cache) = cache.as_mut() {
            instances.push(joined.entry(cache, ctx, current, parent));
        } else {
            instances.push(snapshot_object(instance_entry(ctx, current, parent)));
        }
        stack.extend(instance.children.iter().rev().map(|child| (*child, instance.serial)));
    }
    if service.is_none() {
        // (serials count up from 1; this one is never an instance's)
        let entry = json!({"id":u32::MAX,"parent":0,"class":"MaterialService","name":"MaterialService",
            "properties":materials,"references":{}});
        if cache_on {
            joined.push(&serde_json::to_vec(&entry).unwrap());
        }
        instances.push(entry);
    }
    // (instances no snapshot wrote for a while are let go: a world that left, an instance destroyed)
    if let Some(cache) = cache
        && cache.cached.len() > 65_536
    {
        let recent = cache.snapshots.saturating_sub(4096);
        cache.cached.retain(|_, cached| cached.seen >= recent);
    }
    // Studio renders a ViewportFrame's world at the frame's logical size, whatever the device scale, and
    // stretches that picture over the frame like an image: at 1.5x a part's edge ramps over three device
    // pixels, the bilinear magnification of a one-texel edge (fixtures/viewport-probe-fade.luau, Studio 0.747).
    let dimension = |n: f64| n.ceil().clamp(1.0, 2048.0) as u32;
    let mut descriptor = Map::new();
    descriptor.insert("version".into(), Json::from(1));
    descriptor.insert("width".into(), Json::from(dimension(record.w)));
    descriptor.insert("height".into(), Json::from(dimension(record.h)));
    descriptor.insert(
        "camera".into(),
        json!({"mode":"cFrame","components":components,"fov":fov}),
    );
    descriptor.insert("instances".into(), Json::Array(instances));
    // "If you utilize a Sky within a ViewportFrame, it will reflect the global SkyboxOrientation values. You cannot
    // adjust the angle per ViewportFrame" (the docs' environment/skybox)
    if has_sky(ctx, id) {
        descriptor.insert("skyboxOrientation".into(), json!(lighting_sky_orientation(ctx)));
    }
    // The frame's fill, which the worker draws the world over: Studio draws it into a target cleared to it
    // (viewports.rs; the renderer then draws only the frame's border)
    descriptor.insert("background".into(), node.get("bg").cloned().unwrap_or(Json::Null));
    let bytes = if cache_on { descriptor_bytes(&descriptor, &joined) } else { Vec::new() };
    let descriptor = snapshot_object(descriptor);
    let digest = if cache_on {
        if verify_instances() {
            let whole = serde_json::to_vec(&descriptor).unwrap();
            if whole != bytes {
                mismatch(format_args!("viewport {} snapshot JSON differs from the whole's ({} vs {} bytes)", ctx.state.dom.at(id).serial, bytes.len(), whole.len()));
            }
        }
        Sha256::digest(&bytes)
    } else {
        Sha256::digest(serde_json::to_vec(&descriptor).unwrap())
    };
    let uri = format!("r-interface-viewport://{}/{digest:x}", ctx.state.dom.at(id).serial);
    node.insert("image".into(), json!({"uri":uri,"color":ctx.color(get(id,"ImageColor3")),"transparency":get(id,"ImageTransparency").and_then(Value::as_number).unwrap_or(0.0),"scaleType":"Stretch","rectOffset":[0,0],"rectSize":[0,0]}));
    node.insert("viewport".into(), descriptor);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a frame holds that no picture of Studio's covers: a view under a Camera's 1 degree, and values that are no view
    #[test]
    fn a_kept_field_of_view_is_a_cameras_or_none() {
        let read = [0.01, 0.0174, 2.0944, 2.1, 500.0, f64::INFINITY].map(|value| kept_field_of_view(value).unwrap());
        for (read, degrees) in read.into_iter().zip([1.0, 1.0, 120.0, 2.1, 120.0, 120.0]) {
            assert!((read - degrees).abs() < 1e-3, "{read} degrees, not {degrees}");
        }
        assert_eq!([0.0, -1.0, f64::NAN, f64::NEG_INFINITY].map(kept_field_of_view), [None; 4]);
    }

    /// A snapshot object made of moved maps is the JSON `json!` made of the same values, byte for byte (the digest, and
    /// so the picture's URI, are the same).
    #[test]
    fn moved_objects_serialize_as_copied_ones() {
        let properties = json!({"CFrame": {"CFrame": {"position": [1.5, -0.0, 2.0], "orientation": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]}}, "Transparency": {"Float64": 0.25}});
        let references = json!({"PrimaryPart": 7u32});
        let copied = json!({"id": 12u32, "parent": 3u32, "class": "Part", "name": "Arm".to_string(), "properties": properties, "references": references});
        let mut entry = Map::new();
        entry.insert("id".into(), Json::from(12u32));
        entry.insert("parent".into(), Json::from(3u32));
        entry.insert("class".into(), Json::from("Part"));
        entry.insert("name".into(), Json::from("Arm".to_string()));
        entry.insert("properties".into(), properties.clone());
        entry.insert("references".into(), references.clone());
        let moved = snapshot_object(entry);
        assert_eq!(serde_json::to_vec(&moved).unwrap(), serde_json::to_vec(&copied).unwrap());
        let mut descriptor = Map::new();
        descriptor.insert("version".into(), Json::from(1));
        descriptor.insert("width".into(), Json::from(320u32));
        descriptor.insert("instances".into(), Json::Array(vec![moved.clone()]));
        let copied = json!({"version": 1, "width": 320u32, "instances": vec![copied]});
        assert_eq!(serde_json::to_vec(&snapshot_object(descriptor)).unwrap(), serde_json::to_vec(&copied).unwrap());
    }
}
