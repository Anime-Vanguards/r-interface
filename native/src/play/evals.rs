//! A session's `eval`s whose code yields (stdio.rs): each is kept under an id of its own until its code ends, and its
//! result or error then goes into the reply of the `step` or `frame` it ended in. A run without one does nothing here.
//!
//! A waiting call belongs to the VM it runs in, and the server's can be on a thread of its own, so each side keeps its
//! own ([`Waiting`], in the VM's app data) and only JSON crosses. The run counts how many each side has, so a side
//! with none is never asked.

use r_engine::luau;
use anyhow::{Result, anyhow};
use serde_json::{Value, json};

use crate::engine::lua::globals::{Call, CallOutcome};

/// The yielded calls of one VM, by id, the oldest first
struct Waiting(Vec<(u64, Call)>);

/// The run's yielded evals: the last id given, how many each side still has, and the results not reported yet
#[derive(Default)]
pub(super) struct Evals {
    /// An id is never used twice in a run, the places of its teleports included
    pub last: u64,
    pub client: usize,
    pub server: usize,
    pub ended: Vec<Value>,
}

/// What `call` came to: its values as JSON, its error, or None while its code waits.
fn result_of(lua: &luau::Lua, call: &Call) -> Result<Option<Value>> {
    use r_engine::luau::prelude::*;
    Ok(match call.outcome().map_err(|error| anyhow!("{error}"))? {
        CallOutcome::Finished(values) => {
            let tostring: LuaFunction = lua.globals().and_then(|globals| globals.read("tostring")).map_err(|error| anyhow!("{error}"))?;
            let values: Vec<Value> = values.into_iter().map(|value| crate::engine::script_json(lua, &value).unwrap_or_else(|_| {
                tostring.call_one(&[value]).and_then(|result| result.to_str()).map(Value::String).unwrap_or(Value::Null)
            })).collect();
            Some(json!({"status": "ok", "values": values}))
        }
        CallOutcome::Pending => None,
        CallOutcome::Failed(message, trace) => Some(json!({"status": "error", "message": message, "trace": trace})),
    })
}

/// The reply to an eval that made `call` in `lua`: its result, or `yielded` with `id`, under which it is kept.
pub(super) fn reply_to(lua: &luau::Lua, call: Call, id: u64) -> Result<Value> {
    if let Some(result) = result_of(lua, &call)? {
        return Ok(result);
    }
    let mut waiting = lua.remove_app_data::<Waiting>().map_err(|error| anyhow!("{error}"))?.unwrap_or(Waiting(Vec::new()));
    waiting.0.push((id, call));
    lua.set_app_data(waiting).map_err(|error| anyhow!("{error}"))?;
    Ok(json!({"status": "yielded", "id": id}))
}

/// The results of the evals of `lua` that ended since the last call, each with its id. The others stay, or with
/// `closing` (why their place closes before they end) end with that as their error.
pub(super) fn take_ended(lua: &luau::Lua, closing: Option<&str>) -> Vec<Value> {
    let Some(mut waiting) = lua.remove_app_data::<Waiting>().expect("open eval VM") else { return Vec::new() };
    let mut ended = Vec::new();
    waiting.0.retain(|(id, call)| {
        let mut result = match (result_of(lua, call), closing) {
            (Ok(Some(result)), _) => result,
            (Ok(None), None) => return true,
            (Ok(None), Some(why)) => json!({"status": "error", "message": why}),
            (Err(error), _) => json!({"status": "error", "message": format!("{error:#}")}),
        };
        result["id"] = json!(id);
        ended.push(result);
        false
    });
    if !waiting.0.is_empty() {
        lua.set_app_data(waiting).expect("open eval VM");
    }
    ended
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::{Value, json};

    use super::super::{Options, Play, stdio};

    /// A session on an empty place, and what its commands reply
    struct Session {
        play: Play,
        stats: stdio::Stats,
        dir: std::path::PathBuf,
    }

    impl Session {
        fn new(name: &str) -> Session {
            let dir = crate::test_dirs::unique(name);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("default.project.json"), r#"{"name":"Evals","tree":{"$className":"DataModel"}}"#).unwrap();
            let argv = [dir.to_string_lossy().into_owned(), "--viewport".into(), "64x64".into(), "--offline".into(), "--headless".into()];
            let options = Options::parse(&argv).unwrap();
            Session { play: Play::open_parallel(&options).expect("the place opens"), stats: stdio::Stats::default(), dir }
        }

        fn ask(&mut self, command: Value) -> Value {
            stdio::headless_command(&mut self.play, &command, Path::new("unused"), &mut self.stats, 1.0 / 60.0)
        }

        fn eval(&mut self, side: &str, source: &str) -> Value {
            self.ask(json!({"cmd": "eval", "side": side, "source": source}))
        }

        fn step(&mut self, frames: u32) -> Value {
            let mut reply = self.ask(json!({"cmd": "step", "frames": frames}));
            // (the time and the place's own output are not what these look at)
            reply.as_object_mut().unwrap().retain(|key, _| key != "time" && key != "output");
            reply
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn eval_uses_tostring_beyond_128_nested_tables() {
        if !crate::play::test_process::play("play::evals::tests::eval_uses_tostring_beyond_128_nested_tables") {
            return;
        }
        let mut session = Session::new("evals-depth");
        let reply = session.eval("client", r#"
            local t = {}
            for i = 2, 128 do t = {t} end
            return t, setmetatable({t}, {__tostring = function() return "too deep" end})
        "#);
        let mut value = &reply["values"][0];
        for _ in 2..=128 {
            value = &value[0];
        }
        assert_eq!(value, &json!({}));
        assert_eq!(reply["values"][1], "too deep");
    }

    /// Each yielded eval answers in the step it ends in, under its own id, on both sides; one that never ends is never
    /// reported, and the others don't wait for it. The run closes with it waiting.
    #[test]
    fn a_yielded_evals_result_comes_with_the_step_it_ends_in() {
        if !crate::play::test_process::play("play::evals::tests::a_yielded_evals_result_comes_with_the_step_it_ends_in") {
            return;
        }
        let mut session = Session::new("evals-yielded");
        assert_eq!(session.eval("client", "return 1, 'two'"), json!({"type": "eval", "status": "ok", "values": [1, "two"]}), "one that does not yield is as it was");
        let reply = session.eval("client", r#"
            local t = {n = 0/0, v = Vector3.new(1, 2, 3)}
            local cycle = setmetatable({}, {__tostring = function() return "cycle" end})
            cycle.self = cycle
            return nil, false, {}, {t, t}, {1, nil, 3}, {1, other = true}, 1e17, workspace, cycle, nil
        "#);
        let t = json!({"n": null, "v": [1.0, 2.0, 3.0]});
        assert_eq!(reply["values"], json!([null, false, {}, [t, t], [1, null, 3], [1], 100000000000000000_i64, "Workspace", "cycle", null]));
        assert_eq!(session.step(1), json!({"type": "step"}), "and so is a step without one");

        assert_eq!(session.eval("client", "task.wait(0.5) return 'late'"), json!({"type": "eval", "status": "yielded", "id": 1}));
        assert_eq!(session.eval("server", "task.wait(0.1) return game:GetService('RunService'):IsServer()"), json!({"type": "eval", "status": "yielded", "id": 2}));
        assert_eq!(session.eval("client", "coroutine.yield()")["id"], 3);
        assert_eq!(session.eval("client", "task.wait(0.1) error('broke', 0)")["id"], 4);
        assert_eq!(session.eval("client", "return 5")["status"], "ok", "one between them");

        assert_eq!(session.step(1), json!({"type": "step"}), "none has ended yet");
        let ended = session.step(15)["evals"].clone();
        let of = |id: u64| ended.as_array().unwrap().iter().find(|eval| eval["id"] == id).cloned().unwrap_or_default();
        assert_eq!(ended.as_array().unwrap().len(), 2, "{ended}");
        assert_eq!(of(2), json!({"id": 2, "status": "ok", "values": [true]}));
        assert_eq!((&of(4)["status"], &of(4)["message"]), (&json!("error"), &json!("broke")), "{ended}");
        assert_eq!(session.step(30)["evals"], json!([{"id": 1, "status": "ok", "values": ["late"]}]));
        assert_eq!(session.step(5), json!({"type": "step"}), "each is reported once");
    }

    /// A `frame` carries them as a `step` does, and a result's values are those of the frame it ended in.
    #[test]
    fn a_frame_reply_carries_the_values_as_the_code_returned_them() {
        if !crate::play::test_process::play("play::evals::tests::a_frame_reply_carries_the_values_as_the_code_returned_them") {
            return;
        }
        let mut session = Session::new("evals-frame");
        session.eval("client", "local T = { n = 1 } task.delay(0.2, function() T.n = 2 end) task.wait() return T");
        assert_eq!(session.step(30)["evals"], json!([{"id": 1, "status": "ok", "values": [{"n": 1}]}]));
        session.eval("server", "task.wait() return 7");
        let frame = session.ask(json!({"cmd": "frame", "dt": 0.1}));
        assert_eq!(frame["evals"], json!([{"id": 2, "status": "ok", "values": [7]}]));
    }

    /// A place that closes under them (a teleport's) ends the ones still waiting with the reason.
    #[test]
    fn evals_still_waiting_when_their_place_closes_end_with_an_error() {
        if !crate::play::test_process::play("play::evals::tests::evals_still_waiting_when_their_place_closes_end_with_an_error") {
            return;
        }
        let mut session = Session::new("evals-closing");
        session.eval("client", "coroutine.yield()");
        session.eval("server", "coroutine.yield()");
        session.play.note_ended_evals(Some("the place closed"));
        let ended = session.step(1)["evals"].clone();
        assert_eq!(ended, json!([{"id": 1, "status": "error", "message": "the place closed"}, {"id": 2, "status": "error", "message": "the place closed"}]));
        assert_eq!(session.eval("client", "task.wait() return 1")["id"], 3, "ids go on");
    }
}
