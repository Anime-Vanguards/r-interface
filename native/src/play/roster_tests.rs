//! Play's live host, including the fast boot and window paths that don't use the session's JSON frame command.

use r_engine::luau;
use std::rc::Rc;

use super::{Options, clock_tape, eval_on};
use crate::engine::{Engine, cli};

fn args(roster: &str) -> cli::Args {
    let words = ["--roots", "", "--no-snapshots", "--offline", "--client-profile", roster].map(str::to_string);
    let options = Options::parse(&words).unwrap();
    let mut args = cli::parse_command(&options.engine).unwrap();
    args.play = true;
    args
}

const ROSTER: &str = r#"[{"identity":{"userId":41},"playerScripts":false},{"identity":{"userId":93},"playerScripts":false}]"#;

#[test]
fn live_roster_steps_all_sides_once_per_interval_and_releases_them() {
    let mut args = args(ROSTER);
    args.clock_tape = crate::engine::ClockTapeStart::Record;
    let mut host = cli::Host::start(&args).unwrap();
    host.mount(&args).unwrap();
    let mut others = host.engine.other_clients();
    assert_eq!(others.len(), 1);
    let (lua, other) = others.pop().unwrap();
    let (_, server) = host.engine.peer_server().unwrap();
    let read = |lua: &luau::Lua, engine: &Rc<Engine>, source| eval_on(lua, engine, source, 1).unwrap()["values"].clone();
    let identify = "return game.Players.LocalPlayer.UserId, #game.Players:GetPlayers()";
    assert_eq!(read(&host.lua, &host.engine, identify), serde_json::json!([41, 2]));
    assert_eq!(read(&lua, &other, identify), serde_json::json!([93, 2]));
    read(&lua, &other, "workspace:SetAttribute('LocalMark', 93)");
    let clock = |engine: &Engine| {
        let state = engine.state.borrow();
        (state.sched.frame, state.sched.now)
    };
    let before = [&host.engine, &server, &other].map(|engine| clock(engine));
    let dt = host.engine.state.borrow().sched.frame_duration;
    assert_eq!(host.step_no_export(dt * 0.5, None, None, &[], None).unwrap(), 0);
    assert_eq!(host.step_no_export(dt * 1.5, None, None, &[], None).unwrap(), 2);
    host.frame_typed(dt * 0.25, Some("display"), None, &[], None).unwrap();
    for (engine, (frame, time)) in [&host.engine, &server, &other].into_iter().zip(before) {
        let (after, now) = clock(engine);
        assert_eq!(after - frame, 3);
        assert!((now - time - 2.25 * dt).abs() < 1e-6, "elapsed {} for dt {dt}", now - time);
    }
    let mark = "return workspace:GetAttribute('LocalMark') or 0";
    assert_eq!(read(&host.lua, &host.engine, mark), serde_json::json!([0]));
    assert_eq!(read(&lua, &other, mark), serde_json::json!([93]));
    let clocks = clock_tape::take_from_engine(&host.engine);
    assert_eq!(clocks.len(), 3);
    let weak = Rc::downgrade(&other);
    drop((lua, other, server, host));
    assert!(weak.upgrade().is_none());
}

#[test]
fn only_play_opens_a_live_roster_and_only_on_its_first_client() {
    let mut args = args(ROSTER);
    args.render_client = Some(93.0);
    assert!(cli::Host::start(&args).err().unwrap().contains("first client"));
    args.play = false;
    args.session = true;
    assert!(cli::Host::start(&args).err().unwrap().contains("renders one moment"));
    args.session = false;
    assert!(cli::Host::start(&args).unwrap().mount(&args).unwrap_err().contains("renders one moment"));
}

#[test]
fn live_roster_keeps_player_script_overrides_per_client() {
    let prepared = cli::prepare(&args(r#"[{"playerScripts":false},{},{"playerScripts":false}]"#)).unwrap();
    assert_eq!(prepared.options.profile.player_scripts, Some(false));
    assert_eq!(prepared.options.roster[0].player_scripts, Some(true));
    assert_eq!(prepared.options.roster[1].player_scripts, Some(false));
}
