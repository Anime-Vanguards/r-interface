//! The Luau VM the tests run on keeps its assertions (`LUAU_ASSERT`, `api_check`), which a release build leaves out: Cargo.toml's
//! dev-dependency on mlua-sys asks for them, and nothing else does. Without them a misuse of the stack API corrupts the stack
//! and the tests go on.

#[test]
fn the_tests_luau_vm_stops_at_a_misuse_of_its_stack() {
    const CHILD: &str = "R_INTERFACE_LUAU_ASSERT_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        // (an engine has the VM's failed assertions reported)
        let _engine = crate::engine::Engine::new(crate::engine::Options::default()).expect("engine");
        let lua = mlua::Lua::new();
        // SAFETY: a deliberate api_check failure: the VM asserts before lua_settop touches the stack
        let _ = unsafe { lua.exec_raw::<()>((), |state| mlua::ffi::lua_settop(state, -1000)) };
        unreachable!("the VM went on past its assertion");
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "luau_asserts::the_tests_luau_vm_stops_at_a_misuse_of_its_stack", "--nocapture"])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "the child went on past the assertion\n{stderr}");
    assert!(stderr.lines().any(|line| line.starts_with("r-engine: Luau assertion failed: ") && line.contains("lapi.cpp:")), "no assertion line\n{stderr}");
}
