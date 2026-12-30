use super::{lua as engine_lua, scheduler, session_fixture::*};
use std::rc::Rc;
use serde_json::json;

/// The in-process session API (the native app's path): every reply applies to a SceneStore
/// (changed nodes as patches), and the store then holds exactly the session's full export.
#[test]
fn in_process_session_patches_rebuild_the_scene() {
    let fixture = std::env::temp_dir().join(format!("r-interface-session-test-{}.luau", std::process::id()));
    std::fs::write(
        &fixture,
        r#"
        return function(Target)
            local Frame = Instance.new("Frame")
            Frame.Size = UDim2.fromOffset(100, 50)
            Frame.Parent = Target
            local Label = Instance.new("TextLabel")
            Label.Text = "0"
            Label.Parent = Frame
            local Count = 0
            game:GetService("RunService").Heartbeat:Connect(function()
                Count += 1
                if Count % 8 == 0 then
                    Label.Text = tostring(Count)
                    Frame.BackgroundTransparency = (Count % 16) / 16
                end
                if Count == 40 then
                    Label:Destroy()
                end
            end)
            game:GetService("TweenService"):Create(Frame, TweenInfo.new(0.5), { BackgroundColor3 = Color3.new(1, 0, 0) }):Play()
        end
        "#,
    )
    .unwrap();
    let (lua, _engine, mut session) = mount_fixture(&fixture, None);
    let mut store = crate::scene::SceneStore::default();
    let mut ready = session.ready(&lua).unwrap();
    store.apply_owned(&mut ready).unwrap();
    let mut patches = 0;
    for frame in 0..40 {
        let mut reply = session.frame(&lua, 1.0 / 60.0, if frame % 3 == 0 { Some("display") } else { None }, &[]);
        assert_eq!(reply["type"], "frame", "{reply}");
        // The retained export sends only the nodes it rebuilt (whole nodes, marked for SceneStore)
        if let Some(nodes) = reply.pointer("/delta/nodes").and_then(|n| n.as_array()) {
            assert_eq!(reply["delta"]["retained"], true, "{reply}");
            if nodes.len() < reply["counters"]["nodes"].as_u64().unwrap_or(0) as usize {
                patches += 1;
            }
        }
        store.apply_owned(&mut reply).unwrap();
        let full = full_scene(&mut session, &lua);
        let held = store.to_value();
        assert_eq!(held["nodes"], full["nodes"], "frame {frame}");
        assert_eq!(held["layers"], full["layers"], "frame {frame}");
        for key in ["viewport", "background", "status"] {
            assert_eq!(held[key], full[key], "frame {frame} {key}");
        }
    }
    assert!(patches > 0, "unchanged nodes are not sent again");
    drop(session);
    drop(lua);
    let _ = std::fs::remove_file(fixture);
}

/// A window resized (a `resize` event in a frame: layout/install.rs resize_screen) lays the GUI out at the new size, as a client
/// lays its GUI out again when its window is resized: a Frame half the screen's size follows (its AbsoluteSize's Changed fired
/// once), the camera's ViewportSize is the new size (its Changed fired), and the frame's reply gives the GUI's scene the new
/// viewport. The same size again changes nothing.
#[test]
fn a_resize_event_lays_the_gui_out_at_the_new_size() {
    let fixture = std::env::temp_dir().join(format!("r-interface-session-resize-{}.luau", std::process::id()));
    std::fs::write(
        &fixture,
        r#"
        return function(Target)
            local Frame = Instance.new("Frame")
            Frame.Size = UDim2.fromScale(0.5, 0.5)
            Frame.Parent = Target
            _G.Sizes = 0
            Frame:GetPropertyChangedSignal("AbsoluteSize"):Connect(function()
                _G.Sizes += 1
                _G.Width, _G.Height = Frame.AbsoluteSize.X, Frame.AbsoluteSize.Y
            end)
            workspace.CurrentCamera:GetPropertyChangedSignal("ViewportSize"):Connect(function()
                _G.Viewport = workspace.CurrentCamera.ViewportSize.X
            end)
        end
        "#,
    )
    .unwrap();
    let (lua, engine, mut session) = mount_fixture(&fixture, None);
    let mut store = crate::scene::SceneStore::default();
    let mut ready = session.ready(&lua).unwrap();
    store.apply_owned(&mut ready).unwrap();
    let mut frame = |store: &mut crate::scene::SceneStore, events: &[serde_json::Value]| {
        let mut reply = session.frame(&lua, 1.0 / 60.0, Some("display"), events);
        assert_eq!(reply["type"], "frame", "{reply}");
        store.apply_owned(&mut reply).unwrap();
    };
    frame(&mut store, &[]);
    frame(&mut store, &[]);
    let before = number(&engine, "Sizes");
    let resize = json!({"type": "resize", "width": 1000, "height": 500});
    frame(&mut store, std::slice::from_ref(&resize));
    frame(&mut store, &[]);
    assert_eq!((number(&engine, "Width"), number(&engine, "Height")), (500.0, 250.0));
    assert_eq!(number(&engine, "Sizes"), before + 1.0);
    assert_eq!(number(&engine, "Viewport"), 1000.0);
    let viewport = store.to_value()["viewport"].clone();
    assert_eq!((viewport["width"].as_f64(), viewport["height"].as_f64()), (Some(1000.0), Some(500.0)), "{viewport}");
    frame(&mut store, &[resize]);
    frame(&mut store, &[]);
    assert_eq!(number(&engine, "Sizes"), before + 1.0, "the same size again changes nothing");
    drop(session);
    drop(lua);
    let _ = std::fs::remove_file(fixture);
}

/// A session whose story rebuilds part of its UI: destroyed panels leave nothing behind (instances,
/// layout records, export entries); panels that are removed and not destroyed stay while their
/// handlers capture them (as in Roblox) but keep no export entries; and a panel that comes back is
/// exported again exactly (the store equals the session's full scene throughout).
#[test]
fn a_session_frees_what_a_story_destroys() {
    let fixture = std::env::temp_dir().join(format!("r-interface-rebuild-test-{}.luau", std::process::id()));
    std::fs::write(
        &fixture,
        r#"
        return function(Target)
            local function Build(Name)
                local Panel = Instance.new("Frame")
                Panel.Name = Name
                Panel.Size = UDim2.fromOffset(300, 240)
                local State = { Panel = Panel }
                for Index = 1, 30 do
                    local Button = Instance.new("TextButton")
                    Button.Name = "Button" .. Index
                    Button.Size = UDim2.fromOffset(120, 20)
                    Button.Position = UDim2.fromOffset(Index * 4, Index * 7)
                    Button.Text = Name .. " " .. Index
                    Instance.new("UICorner").Parent = Button
                    Button.Parent = Panel
                    Button.Activated:Connect(function()
                        State.Panel.Visible = false
                    end)
                end
                return Panel
            end
            local Count = 0
            local Current = Build("Panel0")
            Current.Parent = Target
            -- Replaces the panel; the old one is destroyed, or only removed
            function _G.Flip(Destroy)
                Count += 1
                local Old = Current
                Current = Build("Panel" .. Count)
                Current.Parent = Target
                if Destroy then
                    Old:Destroy()
                else
                    Old.Parent = nil
                end
            end
            -- Two panels kept by the story and shown in turn (a cached `show`)
            local Kept
            function _G.Swap()
                Kept = Kept or { Build("KeptA"), Build("KeptB") }
                Current.Parent = nil
                Current = if Current == Kept[1] then Kept[2] else Kept[1]
                Current.Parent = Target
            end
        end
        "#,
    )
    .unwrap();
    let (lua, engine, mut session) = mount_fixture(&fixture, None);
    let mut store = crate::scene::SceneStore::default();
    let mut ready = session.ready(&lua).unwrap();
    store.apply_owned(&mut ready).unwrap();
    // One step: the script, three frames applied to the store (which must equal the full scene),
    // then a collection; returns (instances, layout records, export entries)
    let mut step = |script: &str| {
        run(&lua, &engine, script);
        for _ in 0..3 {
            let mut reply = session.frame(&lua, 1.0 / 60.0, None, &[]);
            assert_eq!(reply["type"], "frame", "{reply}");
            store.apply_owned(&mut reply).unwrap();
        }
        let full = full_scene(&mut session, &lua);
        let held = store.to_value();
        assert_eq!(held["nodes"], full["nodes"], "after {script}");
        assert_eq!(held["layers"], full["layers"], "after {script}");
        scheduler::flush_deferred(&lua, &engine).unwrap();
        for _ in 0..3 {
            lua.gc_collect().unwrap();
            engine_lua::raw::collect(&lua, &engine).unwrap();
        }
        // (the collection's freed instances reach the export cache at its next build)
        session.frame(&lua, 1.0 / 60.0, None, &[]);
        let errors: Vec<String> = engine.state.borrow().output.entries.iter().filter(|e| e.kind == "error").map(|e| e.message.clone()).collect();
        assert!(errors.is_empty(), "{errors:?}");
        let layout = engine.layout().borrow().as_ref().unwrap().counts().0;
        (engine.state.borrow().dom.live_count(), layout, session.export_entries())
    };
    step("_G.Flip(true)");
    let baseline = step("_G.Flip(true)");
    for _ in 0..12 {
        assert_eq!(step("_G.Flip(true)"), baseline, "a destroyed panel left something behind");
    }
    // Removed, not destroyed: 1 + 30 * 2 instances stay per flip, with their layout records and no
    // export entries
    for round in 1..=5 {
        let (instances, layout, entries) = step("_G.Flip(false)");
        assert_eq!(instances, baseline.0 + round * 61, "round {round}");
        assert_eq!(layout, baseline.1 + round * 31, "round {round}");
        assert_eq!(entries, baseline.2, "round {round}: removed panels keep export entries");
    }
    // Panels shown in turn: the hidden one keeps no entries, and comes back as it was
    let first = step("_G.Swap()");
    for _ in 0..6 {
        let now = step("_G.Swap()");
        assert_eq!((now.0, now.2), (first.0, first.2), "swapping kept panels");
    }
    drop(step);
    let (weak_engine, weak_lua) = (Rc::downgrade(&engine), lua.weak());
    drop((session, lua, engine));
    let _ = std::fs::remove_file(fixture);
    assert!(weak_lua.try_upgrade().is_none(), "the Luau VM outlived its fixture");
    assert!(weak_engine.upgrade().is_none(), "the engine outlived its fixture ({} strong references)", weak_engine.strong_count());
}
