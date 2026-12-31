//! What Roblox's public documentation states about joining, spawning, leaving and the web a player's server asks: the cases that take a
//! server and its client (docs_tests.rs has the others). Each `Served(page, quote, { Server = function() ... end, Client =
//! function() ... end }, options)` of `docs/<page>.luau` runs in a loopback pair of its own, as `r-interface play` runs a place
//! (physics on, the player joined once the server's part has run to its first wait), and matches when both parts end without an
//! error. `docs/pair_prelude.luau` has the hooks; the web's answers are [`profile`]'s.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use r_engine::luau::prelude::*;
use r_engine::client_profile::ClientProfile;
use r_engine::lua::globals::{CallOutcome, call};
use r_engine::loopback;

use super::docs_tests::{Reported, report};

const PRELUDE: &str = include_str!("docs/pair_prelude.luau");

/// How long a case may take, in frames of 1/60 s
const FRAMES: u32 = 1800;

const SIDES: [&str; 2] = ["server", "client"];

/// Runs the cases of `source` (docs/`file`.luau), each in a pair of its own, records them and panics with every surprise
fn docs_pairs(file: &str, source: &str) {
    let chunk = format!("{PRELUDE}\n{source}");
    let offset = PRELUDE.matches('\n').count() as u32 + 1;
    // (every run lists the file's cases as it goes through them)
    let mut reported = Vec::new();
    let mut index = 0;
    while index < pair_case(&chunk, index, &mut reported) {
        index += 1;
    }
    report(Some(file), &reported, offset);
}

/// The player of the cases: Ada, who arrived by a teleport, with two friends, a group and an avatar the web knows
fn profile() -> ClientProfile {
    let json = r#"{
        "identity": { "name": "Ada", "displayName": "Ada L.", "userId": 41, "hasVerifiedBadge": true },
        "game": { "gameId": 1 },
        "prompts": {
            "accepts": [
                "PromptPremiumPurchase",
                "PromptSubscriptionPurchase:EXP-900000002"
            ]
        },
        "social": {
            "groups": [{ "id": 7, "rank": 9, "role": "Mod" }],
            "friends": [
                { "userId": 42, "name": "Bo", "displayName": "Bobo", "online": true, "played": true, "universeId": 1, "presence": { "PlaceId": 3, "GameId": "job" } },
                { "userId": 43, "name": "Cy" }
            ]
        },
        "web": {
            "avatars": {
                "41": { "HeadColor": [1, 0, 0], "TorsoColor": [0, 0, 1], "HeightScale": 1.05 },
                "43": {
                    "HeadColor": [1, 0, 0], "TorsoColor": [0, 0, 1], "HeightScale": 1.05, "rigType": "R15",
                    "assets": [{ "id": 1031492, "type": "Hat", "name": "Striped Hat" }, { "id": 13062491, "type": "FaceAccessory", "name": "Vision" }]
                }
            },
            "outfits": { "500": { "HeadColor": [0, 1, 0], "WidthScale": 0.9 } },
            "profileConfigurations": { "41": { "BackgroundAssetId": 1818 } }
        },
        "joinData": { "SourcePlaceId": 11, "Members": [41], "TeleportData": { "Wave": 9 } }
    }"#;
    ClientProfile::parse(json).expect("the pair's profile")
}

/// How one side's part of a case ended: whether it passed, and why not (None until it ends)
type Ending = Option<(bool, Option<String>)>;

/// What both sides of a case report to
#[derive(Clone, Default)]
struct Told {
    /// The file's cases, as the server's chunk goes through them
    listed: Rc<RefCell<Vec<Reported>>>,
    /// How each side's part ended: whether it passed, and why not
    ended: Rc<RefCell<[Ending; 2]>>,
    /// What one side told the other (`Tell`, `Told`)
    notes: Rc<RefCell<HashMap<String, serde_json::Value>>>,
}

/// Starts `chunk` on one side of the pair, for the case `index`
fn begin(lua: &Lua, engine: &Rc<r_engine::Engine>, side: usize, chunk: &str, index: u32, told: &Told) {
    let script = {
        let mut state = engine.state.borrow_mut();
        let class = engine.reflection.class_id("ModuleScript").unwrap();
        crate::engine::instance::create_named(&mut state, &engine.reflection, class, "Case")
    };
    let env = r_engine::lua::modules::environment(lua, engine, script).expect("environment");
    hooks(lua, engine, &env, side, index, told).expect("the pair's hooks");
    let function = lua.load_in("=Case", chunk, &env).expect("compile");
    let call = call(lua, engine, function, LuaMultiValue::new()).expect("call");
    if let CallOutcome::Failed(message, _) = call.outcome().unwrap() {
        panic!("the {}'s chunk failed: {message}", SIDES[side]);
    }
}

/// Stores `item` of the enum `kind` as a service's `property`, as a place file that saves it gives a server: some a script can't write
fn save(engine: &r_engine::Engine, service: &str, property: &str, kind: &str, item: &str) -> Option<()> {
    let service = r_engine::services::get_service(engine, engine.world().game, service).ok()?;
    let (name, item) = (engine.reflection.name_id(property)?, engine.reflection.enum_item(kind, item)?);
    r_engine::instance::raw_set_silent(&mut engine.state.borrow_mut(), &engine.reflection, service, name, r_engine::Value::EnumItem(item));
    Some(())
}

/// The prelude's hooks
fn hooks(lua: &Lua, engine: &Rc<r_engine::Engine>, env: &LuaTable, side: usize, index: u32, told: &Told) -> LuaResult<()> {
    env.raw_put("Side", ["Server", "Client"][side])?;
    env.raw_put("Only", index + 1)?;
    let listed = told.listed.clone();
    let register = lua.create_action(c"Register", move |_, args| {
        let page: String = LuaValue::argument(args, 0)?;
        let quote: String = LuaValue::argument(args, 1)?;
        let line: u32 = LuaValue::argument(args, 2)?;
        let known: Option<String> = LuaValue::argument(args, 3)?;
        let covers: Option<String> = LuaValue::argument(args, 4)?;
        if side == 0 {
            listed.borrow_mut().push((page, quote, line, false, None, known, false, covers, None));
        }
        Ok(())
    })?;
    env.raw_put("Register", register)?;
    let ended = told.ended.clone();
    let end = lua.create_action(c"Ended", move |_, args| {
        let end: (bool, Option<String>) = (LuaValue::argument(args, 0)?, LuaValue::argument(args, 1)?);
        ended.borrow_mut()[side] = Some(end);
        Ok(())
    })?;
    env.raw_put("Ended", end)?;
    let notes = told.notes.clone();
    let tell = lua.create_action(c"Tell", move |lua, args| {
        let name: String = LuaValue::argument(args, 0)?;
        let value: LuaValue = LuaValue::argument(args, 1)?;
        let value = crate::engine::script_json(lua, &value)?;
        notes.borrow_mut().insert(name, value);
        Ok(())
    })?;
    env.raw_put("Tell", tell)?;
    let notes = told.notes.clone();
    let read = lua.create_function_one(c"Told", move |lua, args| {
        let name: String = LuaValue::argument(args, 0)?;
        let value = notes.borrow().get(&name).cloned();
        value.map_or(Ok(LuaValue::Nil), |value| lua.from_json(&value))
    })?;
    env.raw_put("Told", read)?;
    if let Some(on_request) = r_engine::lua::stubs::on_request(lua).filter(|_| side == 0) {
        env.raw_put("OnRequest", on_request)?;
    }
    if side == 0 {
        let server = Rc::downgrade(engine);
        let saved = lua.create_action(c"Saved", move |_, args| {
            let service: String = LuaValue::argument(args, 0)?;
            let property: String = LuaValue::argument(args, 1)?;
            let kind: String = LuaValue::argument(args, 2)?;
            let item: String = LuaValue::argument(args, 3)?;
            let engine = server.upgrade().ok_or_else(|| LuaError::message("the server is gone"))?;
            save(&engine, &service, &property, &kind, &item).ok_or_else(|| LuaError::message(format!("no {service}.{property} or Enum.{kind}.{item}")))
        })?;
        env.raw_put("Saved", saved)?;
    }
    Ok(())
}

/// Runs the case `index` of `chunk` in a pair of its own, adds it to `reported` and gives how many cases the chunk holds
fn pair_case(chunk: &str, index: u32, reported: &mut Vec<Reported>) -> u32 {
    let mut options = crate::engine::options();
    options.run_context = r_engine::RunContext::Loopback;
    options.mode = "play".to_string();
    options.physics = true;
    options.profile = profile();
    let project = r_engine::mount::ProjectSpec::default();
    let client = loopback::start(&crate::engine::new_engine, &options, &project, loopback::Spec::default(), &|_, _| {}).expect("a pair");
    let (server_lua, server) = client.engine.peer_server().expect("the pair's server");
    let told = Told::default();
    begin(&server_lua, &server, 0, chunk, index, &told);
    let count = told.listed.borrow().len() as u32;
    let Some(mut case) = told.listed.borrow().get(index as usize).cloned() else { return count };
    loopback::join(&client.lua, &client.engine).expect("the join");
    begin(&client.lua, &client.engine, 1, chunk, index, &told);
    for _ in 0..FRAMES {
        // (one part's failure is the case's: the other may wait for what never comes)
        let over = {
            let ended = told.ended.borrow();
            ended.iter().all(Option::is_some) || ended.iter().flatten().any(|(passed, _)| !passed)
        };
        if over {
            break;
        }
        loopback::step_pair(&client.lua, &client.engine, Some(1.0 / 60.0)).expect("a frame");
    }
    let ended = told.ended.borrow();
    let ends = || ended.iter().zip(SIDES);
    let failed = ends().find_map(|(end, side)| match end {
        Some((false, message)) => Some(format!("{side}: {}", message.as_deref().unwrap_or("failed"))),
        _ => None,
    });
    let waiting = ends().find(|(end, _)| end.is_none()).map(|(_, side)| format!("the {side}'s part never ended"));
    case.4 = failed.or(waiting);
    case.3 = case.4.is_none();
    reported.push(case);
    count
}

/// Runs one file from disk (R_INTERFACE_DOCS_CASE), to write cases without building again
#[test]
#[ignore]
fn docs_pairs_from_a_file() {
    let file = std::env::var("R_INTERFACE_DOCS_CASE").expect("R_INTERFACE_DOCS_CASE");
    docs_pairs("the file", &std::fs::read_to_string(&file).unwrap());
}

#[test]
fn joining_spawning_and_leaving_as_documented() {
    docs_pairs("joining", include_str!("docs/joining.luau"));
}

#[test]
fn friends_names_and_arrivals_as_documented() {
    docs_pairs("social", include_str!("docs/social.luau"));
}
