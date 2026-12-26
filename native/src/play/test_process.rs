//! A process of its own for a unit test that changes what a whole process shares, its environment above all.
//!
//! The unit tests run on the threads of one process: a variable one of them sets is there for every other, and one that puts
//! the engine's settings back as it saw them a moment ago undoes what another has set since. How often two of them meet
//! depends on how busy the machine is.

use std::process::Command;

/// Set to the test's name in its own process. (No `R_INTERFACE_`, `R_ENGINE_` or `R_OBJECT_` name: those are the settings such a
/// test is about.)
const ALONE: &str = "UNIT_TEST_ALONE";

/// Whether this process runs the test `name` and nothing else. If not, runs it in one that does and checks that it passed there:
/// `if !test_process::alone("play::tests::the_test") { return; }`
pub(crate) fn alone(name: &str) -> bool {
    if std::env::var_os(ALONE).is_some_and(|alone| alone == name) {
        return true;
    }
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env(ALONE, name)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    // (a name no test has runs none and succeeds)
    assert!(output.status.success() && stdout.contains("1 passed"), "{name}, in a process of its own:\n{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
    false
}

/// Whether this process runs one test alone ([`alone`]).
pub(crate) fn is_alone() -> bool {
    std::env::var_os(ALONE).is_some()
}
