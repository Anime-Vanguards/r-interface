//! A project's places (docs/projects.md): named sets of source roots, read from the project's
//! `r-interface.json`, for runs that give no `--roots` (the desktop storybook's catalog and stories, the render
//! service's story listing and change watching).
//!
//! ```json
//! { "places": [ { "name": "client", "roots": ["shared", "client"] }, { "name": "server", "roots": ["shared", "server"] } ] }
//! ```
//!
//! Roots are relative to the project directory (absolute ones are kept as they are). The engine reads
//! its per-root settings from the same `r-interface.json` (`placeIds`, `modelAssets`, ...) keyed by the root
//! folder's name, so roots are usually direct children of the project. The first place is the default.
//! A project without `places` (or without an `r-interface.json`) has one place, `default`, whose root is the
//! project directory itself. cli/places.mjs reads the same file the same way: comments and trailing commas are
//! fine, and one that can't be read is said on stderr.

use std::path::{Path, PathBuf};

/// The place a project declares without `places`
pub const DEFAULT_PLACE: &str = "default";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub name: String,
    pub roots: Vec<PathBuf>,
}

/// What the project directory `dir`'s `r-interface.json` holds, read as the engine reads it: `Ok(None)` without one, `Err`
/// with the reason for one that can't be read
fn read_settings(dir: &Path) -> Result<Option<serde_json::Value>, String> {
    let bytes = match std::fs::read(dir.join("r-interface.json")) {
        Ok(bytes) => bytes,
        Err(error) if matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    r_engine::project::data_files::read_json(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).map(Some)
}

/// What the project directory `dir`'s `r-interface.json` holds; None without one, and for one that can't be read, which is
/// said once: a run that quietly left the file out would mount something else than the project asks for
pub fn settings(dir: &Path) -> Option<serde_json::Value> {
    static REFUSED: std::sync::Mutex<std::collections::BTreeSet<PathBuf>> = std::sync::Mutex::new(std::collections::BTreeSet::new());
    read_settings(dir).unwrap_or_else(|reason| {
        let file = dir.join("r-interface.json");
        if REFUSED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(file.clone()) {
            eprintln!("r-interface: {} is not used: {reason}", file.display());
        }
        None
    })
}

/// The project's places in the order `r-interface.json` lists them; never empty
pub fn places(project: &Path) -> Vec<Place> {
    let declared = settings(project)
        .and_then(|config| config.get("places").and_then(|places| places.as_array()).cloned())
        .unwrap_or_default();
    let mut result: Vec<Place> = Vec::new();
    for place in &declared {
        let Some(name) = place.get("name").and_then(|name| name.as_str()) else { continue };
        if name.is_empty() || result.iter().any(|known| known.name == name) {
            continue;
        }
        let roots = place
            .get("roots")
            .and_then(|roots| roots.as_array())
            .map(|roots| roots.iter().filter_map(|root| root.as_str()).filter(|root| !root.is_empty()).map(|root| project.join(root)).collect())
            .unwrap_or_default();
        result.push(Place { name: name.to_string(), roots });
    }
    if result.is_empty() {
        result.push(Place { name: DEFAULT_PLACE.into(), roots: vec![project.to_path_buf()] });
    }
    result
}

/// The place named `name`, if the project has it
pub fn place_named(project: &Path, name: &str) -> Option<Place> {
    places(project).into_iter().find(|place| place.name == name)
}

/// The place a file runs in: the first place with a root that holds it, else the default (first) place
pub fn place_of(project: &Path, file: &Path) -> Place {
    let mut places = places(project);
    let index = places.iter().position(|place| place.roots.iter().any(|root| file.starts_with(root))).unwrap_or(0);
    places.swap_remove(index)
}

/// Every root of the project once, with the first place that lists it (a root two places share
/// belongs to the first)
pub fn roots(project: &Path) -> Vec<(PathBuf, String)> {
    let mut result: Vec<(PathBuf, String)> = Vec::new();
    for place in places(project) {
        for root in place.roots {
            if !result.iter().any(|(known, _)| *known == root) {
                result.push((root, place.name.clone()));
            }
        }
    }
    result
}

/// The roots of `place` joined as `--roots` takes them
pub fn joined(place: &Place) -> String {
    place.roots.iter().map(|root| root.display().to_string()).collect::<Vec<_>>().join(";")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A new folder each call
    fn project(config: Option<&str>) -> PathBuf {
        let directory = crate::test_dirs::unique("r-interface-places");
        std::fs::create_dir_all(&directory).unwrap();
        if let Some(config) = config {
            std::fs::write(directory.join("r-interface.json"), config).unwrap();
        }
        directory
    }

    #[test]
    fn a_project_without_places_is_one_default_place_at_its_root() {
        let directory = project(None);
        assert_eq!(places(&directory), vec![Place { name: "default".into(), roots: vec![directory.clone()] }]);
        assert_eq!(place_of(&directory, &directory.join("a/b.story.luau")).name, "default");
        std::fs::write(directory.join("r-interface.json"), r#"{ "placeIds": {} }"#).unwrap();
        assert_eq!(places(&directory).len(), 1);
        std::fs::remove_dir_all(directory).unwrap();
    }

    /// The file is read as the engine reads it for its own settings; one it refuses has a reason to give
    #[test]
    fn a_file_with_comments_declares_its_places_and_a_broken_one_has_a_reason() {
        let directory = project(Some("{\n\t// the game\n\t\"places\": [ { \"name\": \"client\", \"roots\": [\"client\"], }, ],\n}"));
        assert_eq!(places(&directory).iter().map(|place| place.name.as_str()).collect::<Vec<_>>(), ["client"]);
        assert!(crate::rojo::declares_places(&directory));
        std::fs::write(directory.join("r-interface.json"), r#"{ "places": [ { "name": "client" "#).unwrap();
        assert!(read_settings(&directory).is_err());
        assert_eq!(places(&directory)[0].name, DEFAULT_PLACE);
        std::fs::remove_file(directory.join("r-interface.json")).unwrap();
        assert_eq!(read_settings(&directory), Ok(None));
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn places_keep_their_order_and_a_shared_root_belongs_to_the_first() {
        let directory = project(Some(
            "\u{feff}{ \"places\": [ { \"name\": \"client\", \"roots\": [\"shared\", \"client\"] }, { \"name\": \"server\", \"roots\": [\"shared\", \"server\"] }, { \"name\": \"client\", \"roots\": [] } ] }",
        ));
        let all = places(&directory);
        assert_eq!(all.iter().map(|place| place.name.as_str()).collect::<Vec<_>>(), ["client", "server"]);
        assert_eq!(all[1].roots, vec![directory.join("shared"), directory.join("server")]);
        assert_eq!(place_of(&directory, &directory.join("server/X.story.luau")).name, "server");
        assert_eq!(place_of(&directory, &directory.join("shared/X.story.luau")).name, "client");
        assert_eq!(place_of(&directory, &directory.join("elsewhere/X.story.luau")).name, "client");
        assert_eq!(place_named(&directory, "server").unwrap().roots.len(), 2);
        assert!(place_named(&directory, "missing").is_none());
        let roots = roots(&directory);
        assert_eq!(roots.iter().map(|(_, place)| place.as_str()).collect::<Vec<_>>(), ["client", "client", "server"]);
        assert_eq!(joined(&all[0]), format!("{};{}", directory.join("shared").display(), directory.join("client").display()));
        std::fs::remove_dir_all(directory).unwrap();
    }
}
