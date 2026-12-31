//! Luau hooks shared by input, documentation and export tests.
use std::rc::Rc;
use r_engine::luau::prelude::*;
use serde_json::{Value as Json, json};
use super::{Cx, hit, scrolling};
use crate::engine::{Engine, InstanceId, lua::{self as engine_lua, instance_value}, scheduler};

pub fn id_of(value: &LuaValue) -> LuaResult<InstanceId> {
    engine_lua::instance_id(value).ok_or_else(|| LuaError::message("instance expected"))
}

pub fn to_lua(lua: &Lua, value: &Json) -> LuaResult<LuaValue> {
    lua.from_json_plain(value)
}

/// The test hooks as globals of a script environment.
pub(super) fn hooks(lua: &Lua, engine: &Rc<Engine>, env: &LuaTable) -> LuaResult<()> {
    let input = super::get(engine).unwrap();
    macro_rules! hook {
        ($e:ident, $i:ident, $name:literal, $kind:ident, |$lua:ident, $args:ident| $body:expr) => {{
            let $e = $e.clone();
            let $i = $i.clone();
            let f = lua.$kind($name, move |$lua, $args| {
                let ($e, $i) = (&$e, &$i);
                let _ = ($e, $i);
                $body
            })?;
            env.raw_put($name.to_str().unwrap(), f)?;
        }};
    }
    hook!(engine, input, c"Dispatch", create_action, |lua, args| {
        let event: LuaValue = LuaValue::argument(args, 0)?;
        input.dispatch(lua, engine, &crate::engine::script_json(lua, &event)?)
    });
    hook!(engine, input, c"Flush", create_action, |lua, _args| scheduler::flush_deferred(lua, engine));
    // (the frame's input step alone: the mouse's move and the gamepad's input a frame takes there)
    hook!(engine, input, c"TakeInput", create_action, |lua, _args| input.take_movement(lua, engine));
    hook!(engine, input, c"UpdateAll", create_action, |_lua, _args| {
        crate::engine::layout::update_all(engine);
        Ok(())
    });
    hook!(engine, input, c"Step", create_action, |lua, args| {
        let dt: f64 = LuaValue::argument(args, 0)?;
        scrolling::step(&Cx { lua, engine, i: input }, dt)
    });
    hook!(engine, input, c"StepDisplay", create_action, |lua, args| {
        let dt: f64 = LuaValue::argument(args, 0)?;
        scheduler::step_display_duration(lua, engine, dt).map(|_| ())
    });
    hook!(engine, input, c"Order", create_scalar, |lua, _args| {
        let order = input.draw_order(engine);
        let names = lua.create_table()?;
        for entry in order.iter() {
            names.raw_push(engine.state.borrow().dom.at(entry.id).name.to_string())?;
        }
        Ok(names)
    });
    hook!(engine, input, c"Contains", create_scalar, |_lua, args| {
        let index: usize = LuaValue::argument(args, 0)?;
        let x: f64 = LuaValue::argument(args, 1)?;
        let y: f64 = LuaValue::argument(args, 2)?;
        let order = input.draw_order(engine);
        Ok(hit::contains(&order[index - 1], x, y))
    });
    hook!(engine, input, c"HitAt", create_scalar, |lua, args| {
        let x: f64 = LuaValue::argument(args, 0)?;
        let y: f64 = LuaValue::argument(args, 1)?;
        let list = lua.create_table()?;
        for id in input.hit_at(engine, x, y) {
            list.raw_push(instance_value(lua, engine, id)?)?;
        }
        Ok(list)
    });
    hook!(engine, input, c"Interactable", create_scalar, |_lua, args| {
        let object: LuaValue = LuaValue::argument(args, 0)?;
        Ok(input.interactable(&engine.state.borrow(), id_of(&object)?))
    });
    hook!(engine, input, c"Enable", create_action, |_lua, args| {
        let on: bool = LuaValue::argument(args, 0)?;
        input.enable_presentation(engine, on);
        Ok(())
    });
    hook!(engine, input, c"Apply", create_scalar, |lua, args| {
        let packet: LuaValue = LuaValue::argument(args, 0)?;
        let phase: Option<String> = LuaValue::argument(args, 1)?;
        input.apply_presentation(lua, engine, &crate::engine::script_json(lua, &packet)?, phase.as_deref().unwrap_or(""))
    });
    hook!(engine, input, c"Snapshot", create_scalar, |lua, _args| match input.presentation_snapshot(lua, engine) {
        Some(snapshot) => to_lua(lua, &snapshot),
        None => Ok(LuaValue::Nil),
    });
    hook!(engine, input, c"Route", create_scalar, |lua, args| {
        let list: LuaTable = LuaValue::argument(args, 0)?;
        let notches: f64 = LuaValue::argument(args, 1)?;
        let taker: Option<f64> = LuaValue::argument(args, 2)?;
        let shift: Option<bool> = LuaValue::argument(args, 3)?;
        let mut ids = Vec::new();
        for value in list.sequence::<LuaValue>() {
            ids.push(id_of(&value?)?);
        }
        let taker = taker.map(|t| json!(t));
        let (taken, ..) = scrolling::route(&Cx { lua, engine, i: input }, &ids, notches, shift.unwrap_or(false), taker.as_ref());
        match taken {
            Some(id) => instance_value(lua, engine, id),
            None => Ok(LuaValue::Nil),
        }
    });
    hook!(engine, input, c"Stop", create_action, |lua, args| {
        let object: LuaValue = LuaValue::argument(args, 0)?;
        scrolling::stop(&Cx { lua, engine, i: input }, id_of(&object)?);
        Ok(())
    });
    hook!(engine, input, c"Serial", create_scalar, |_lua, args| {
        let object: LuaValue = LuaValue::argument(args, 0)?;
        Ok(engine.state.borrow().dom.at(id_of(&object)?).serial)
    });
    hook!(engine, input, c"TakeClipboard", create_scalar, |lua, _args| match input.take_clipboard() {
        Some(bytes) => Ok(LuaValue::String(lua.create_string(&bytes)?)),
        None => Ok(LuaValue::Nil),
    });
    Ok(())
}

/// [`run`] with more globals: `extra` adds them to the script's environment after the test hooks.
pub fn run_with(lua: &Lua, engine: &Rc<Engine>, source: &str, extra: &dyn Fn(&Lua, &LuaTable) -> LuaResult<()>) {
    run_named(lua, engine, source, "test script failed", extra);
}

/// [`run_with`], `failed` before the script's error; returns the script's environment
pub(super) fn run_named(lua: &Lua, engine: &Rc<Engine>, source: &str, failed: &str, extra: &dyn Fn(&Lua, &LuaTable) -> LuaResult<()>) -> LuaTable {
    crate::engine::run_script(lua, engine, source, failed, &|lua, env| {
        hooks(lua, engine, env)?;
        extra(lua, env)
    })
}

/// [`start_with`] for options of the caller's own
pub fn start_options(options: r_engine::Options) -> (Lua, Rc<Engine>) {
    let engine = crate::engine::new_engine(options).expect("engine");
    let lua = Lua::new().unwrap();
    crate::engine::start_for_test(&lua, &engine).expect("start");
    engine.state.borrow_mut().sched.set_main_thread(&lua.current_thread().unwrap());
    (lua, engine)
}
