//! The asset files a play run's scripts load (the animations a character's Animate plays, sounds, the images and meshes
//! scripts read), downloaded by this process: as anyone can have them, with no account, no API key and no program to
//! install or name. The engine would ask an asset worker, which a release build has none of.
//!
//! Where a worker is there (the engine's own lookup: `R_ENGINE_ASSET_WORKER`), it is asked, as before: it can have assets of
//! the game's that are not public.

use std::{path::Path, sync::Arc};

use super::{Engine, animation, fetches, project::model_assets::AssetWorker};
use crate::download::Downloader;

/// Has `engine`, a side of a play run, download what its scripts load; `live`: beside the frames of a window.
pub fn load(engine: &Engine, live: bool) {
    animation::enable(engine, animation::Loading { directories: Vec::new(), download: true });
    let repo = &engine.options.repo;
    // (the tests run as on a machine without a worker)
    if cfg!(test) || AssetWorker::executable(repo).is_err() {
        let downloader = Downloader::public(repo);
        engine.set_asset_download(Arc::new(move |uri, out| fetch(&downloader, uri, out)));
    }
    if live {
        fetches::prepare(engine);
    }
}

/// Downloads asset `uri` (the engine's `rbxassetid://<id>[?version=<version>]`) into `out`, whole or not at all.
fn fetch(downloader: &Downloader, uri: &str, out: &Path) -> Result<(), String> {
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

#[cfg(all(test, feature = "desktop"))]
mod tests {
    use rbx_dom_weak::{InstanceBuilder, WeakDom, types::Variant};
    use serde_json::json;

    use super::*;
    use crate::download::tests::{Fake, STAND_INS, ok, status};

    /// A KeyframeSequence of 1.5 s that turns the rig's torso, as its file
    fn clip() -> Vec<u8> {
        let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
        let keyframe = |time: f32| {
            let torso = InstanceBuilder::new("Pose").with_name("Torso").with_property("Weight", Variant::Float32(1.0));
            InstanceBuilder::new("Keyframe").with_property("Time", Variant::Float32(time)).with_child(InstanceBuilder::new("Pose").with_name("HumanoidRootPart").with_child(torso))
        };
        let sequence = dom.insert(dom.root_ref(), InstanceBuilder::new("KeyframeSequence").with_child(keyframe(0.0)).with_child(keyframe(1.5)));
        let mut file = Vec::new();
        rbx_binary::to_writer(&mut file, &dom, &[sequence]).unwrap();
        file
    }

    /// Asset delivery with one public animation, 4201; any other is private
    fn delivery() -> Arc<Fake> {
        let clip = clip();
        Fake::new(move |request| match request.url.as_str() {
            "https://assetdelivery.roblox.com/v1/assetId/4201" | "https://assetdelivery.roblox.com/v1/assetId/4201/version/3" => ok(r#"{"location":"https://cdn.example.com/4201"}"#),
            "https://cdn.example.com/4201" => ok(clip.clone()),
            _ => status(403, &[], r#"{"errors":[{"code":403,"message":"User is not authorized to access Asset."}]}"#),
        })
    }

    /// Both sides of a play run play a public animation that nothing on the machine has, with no worker named: its track has
    /// the clip's length and moves. One that is not public says so, and neither message nor request knows of a sign-in.
    #[test]
    fn a_play_runs_animations_load_with_no_setup() {
        let dir = crate::test_dirs::unique("play-animations");
        let (client, server, repo) = (dir.join("client"), dir.join("server"), dir.join("repo"));
        for folder in [&client, &server, &repo] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::fs::write(
            dir.join("default.project.json"),
            r#"{"name":"Animations","tree":{"$className":"DataModel","StarterPlayer":{"$className":"StarterPlayer","StarterPlayerScripts":{"$className":"StarterPlayerScripts","$path":"client"}},"ServerScriptService":{"$className":"ServerScriptService","$path":"server"}}}"#,
        )
        .unwrap();
        let script = r#"
local Model = Instance.new("Model")
local Root = Instance.new("Part")
Root.Name = "HumanoidRootPart"
Root.Anchored = true
Root.Parent = Model
local Torso = Instance.new("Part")
Torso.Name = "Torso"
Torso.Parent = Model
local Joint = Instance.new("Motor6D")
Joint.Name = "RootJoint"
Joint.Part0, Joint.Part1 = Root, Torso
Joint.Parent = Root
local Humanoid = Instance.new("Humanoid")
Humanoid.Parent = Model
local Animator = Instance.new("Animator")
Animator.Parent = Humanoid
Model.Parent = workspace
local function Track(Id)
	local Animation = Instance.new("Animation")
	Animation.AnimationId = Id
	local Made = Animator:LoadAnimation(Animation)
	Made.Looped = true
	Made:Play()
	return Made
end
_G.Public, _G.Private = Track("rbxassetid://4201"), Track("rbxassetid://4202")
"#;
        std::fs::write(client.join("Play.client.luau"), script).unwrap();
        std::fs::write(server.join("Play.server.luau"), script).unwrap();
        let delivery = delivery();
        STAND_INS.lock().unwrap().push((repo.clone(), delivery.clone()));

        let options = crate::play::Options::parse(&[dir.to_string_lossy().into_owned()]).unwrap();
        let mut args = super::super::cli::parse_command(&super::super::cli::with_rojo_project(&options.engine).unwrap()).unwrap();
        args.play = true;
        args.engine.repo = Some(repo.to_string_lossy().into_owned());
        args.engine.client_profiles.push(r#"{"playerScripts":false}"#.into());
        let mut host = super::super::cli::Host::start_with(&args, None).unwrap();
        host.mount(&args).unwrap();
        for _ in 0..60 {
            host.handle(&json!({"cmd": "frame", "dt": 1.0 / 60.0, "events": []})).unwrap();
        }
        const READ: &str = "return _G.Public.Length, _G.Public.IsPlaying and _G.Public.TimePosition > 0, _G.Private.Length";
        let on_client = crate::play::eval_on(&host.lua, &host.engine, READ, 1).unwrap();
        let on_server = host.engine.with_server(|lua, server| crate::play::eval_on(lua, server, READ, 1).unwrap()).unwrap();
        let lines: Vec<String> = host.engine.state.borrow().output.entries.iter().map(|entry| entry.json().to_string()).collect();
        drop(host);
        STAND_INS.lock().unwrap().retain(|(held, _)| *held != repo);
        let _ = std::fs::remove_dir_all(&dir);

        for side in [&on_client, &on_server] {
            assert_eq!(*side, json!({"status": "ok", "values": [1.5, true, 0]}), "{lines:#?}");
        }
        assert!(lines.iter().any(|line| line.contains("asset 4202 is not public")), "{lines:#?}");
        assert!(!lines.iter().any(|line| line.contains("R_ENGINE_ASSET_WORKER") || line.contains("asset worker") || line.contains("cookie")), "{lines:#?}");
        let asked = delivery.seen();
        assert!(asked.iter().all(|request| request.cookie.is_none() && request.authorization.is_none() && request.api_key.is_none()), "{asked:#?}");
        assert!(asked.iter().all(|request| request.url.contains("/4201") || request.url.ends_with("/4202")), "public requests for the two only: {asked:#?}");
    }

    #[test]
    fn a_pinned_version_is_asked_for_and_written_whole() {
        let dir = crate::test_dirs::unique("script-assets");
        std::fs::create_dir_all(&dir).unwrap();
        let delivery = delivery();
        let downloader = Downloader::for_tests(&dir.join("assets"), delivery.clone());
        let out = dir.join("4201-v3.rbxm");
        fetch(&downloader, "rbxassetid://4201?version=3", &out).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), clip());
        assert_eq!(delivery.urls(), ["https://assetdelivery.roblox.com/v1/assetId/4201/version/3", "https://cdn.example.com/4201"]);
        assert!(fetch(&downloader, "rbxassetid://4202", &dir.join("4202.rbxm")).is_err());
        assert!(!dir.join("4202.rbxm").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
