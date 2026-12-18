//! What the tests that compare r-interface with a Roblox client's recorded answers found, for the parity page
//! (tools/parity-page/README.md). Each such test calls [`record`] with every case it compared and the ones that
//! differ, known differences included, before it asserts. When `R_INTERFACE_PARITY_RECORDS` names a folder (CI sets it), the
//! record is written there as `<id>.json`; otherwise nothing is written. A test that skips its cases (no Studio fonts)
//! records nothing, so the page never counts a skipped case as a match.

/// A case that differs from the client: what it is, and the repository file that holds it (its fixture or capture).
pub(crate) struct Miss {
    pub name: String,
    pub path: String,
}

impl Miss {
    pub(crate) fn new(name: impl Into<String>, path: impl Into<String>) -> Self {
        Miss { name: name.into(), path: path.into() }
    }
}

/// Records `total` cases of the group `id` (tools/parity-page/collect.mjs says what each group is), of which `misses`
/// differ from the client.
pub(crate) fn record(id: &str, total: usize, misses: &[Miss]) {
    let Some(dir) = std::env::var_os("R_INTERFACE_PARITY_RECORDS") else { return };
    assert!(misses.len() <= total, "{id}: {} misses of {total} cases", misses.len());
    let failing: Vec<serde_json::Value> = misses.iter().map(|m| serde_json::json!({ "name": m.name, "path": m.path })).collect();
    let body = serde_json::json!({ "id": id, "total": total, "match": total - misses.len(), "failing": failing });
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("parity records folder");
    std::fs::write(dir.join(format!("{id}.json")), serde_json::to_string_pretty(&body).expect("record")).expect("parity record");
}

/// One case of a group recorded case by case ([`record_cases`]): its name, the documented member it checks (`page`, such
/// as `GuiService.SelectedObject`, which the parity page's API coverage counts) and any others it checks too (`covers`),
/// the repository file and line that hold it, and whether it matched. A case that did not match says why in `note` (its known difference, or "not run: ...").
pub(crate) struct Case {
    pub name: String,
    pub page: String,
    pub covers: Vec<String>,
    pub path: String,
    pub line: u32,
    pub matched: bool,
    pub note: Option<String>,
    /// It needs a Roblox Studio install (tools/parity-page/installed.mjs)
    pub needs_install: bool,
    /// It did not run on this machine
    pub not_run: bool,
}

/// Records the group `id` case by case: every case by name, the matching ones as `passing` and the rest as `failing`
/// with their notes, so the page names each case it counts.
pub(crate) fn record_cases(id: &str, cases: &[Case]) {
    let Some(dir) = std::env::var_os("R_INTERFACE_PARITY_RECORDS") else { return };
    let entry = |c: &Case| {
        let mut v = serde_json::json!({ "name": c.name, "page": c.page, "path": c.path, "line": c.line });
        if !c.covers.is_empty() {
            v["covers"] = serde_json::json!(c.covers);
        }
        if let Some(note) = &c.note {
            v["note"] = serde_json::json!(note);
        }
        if c.needs_install {
            v["needs"] = serde_json::json!("studio-install");
        }
        if c.not_run {
            v["not_run"] = serde_json::json!(true);
        }
        v
    };
    let passing: Vec<serde_json::Value> = cases.iter().filter(|c| c.matched).map(entry).collect();
    let failing: Vec<serde_json::Value> = cases.iter().filter(|c| !c.matched).map(entry).collect();
    let body = serde_json::json!({ "id": id, "total": cases.len(), "match": passing.len(), "failing": failing, "passing": passing });
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("parity records folder");
    std::fs::write(dir.join(format!("{id}.json")), serde_json::to_string_pretty(&body).expect("record")).expect("parity record");
}
