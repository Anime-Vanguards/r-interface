//! Inventories the parsers, so that a path option, positional input or request field cannot be added
//! without the release binary's path check covering it.
//!
//! A hand-kept list of path options kept missing ones. This module finds the options and request
//! fields in the source instead, and fails until each one is either a checked path or listed here
//! as a value that is not a path. The installed tests take their option list from the production
//! table (`path_flags`), never from a copy.
use super::{NativeOptions, native_dir, process::LockedLaunch};
use proc_macro2::{TokenStream, TokenTree};
use std::{collections::{BTreeMap, BTreeSet}, path::{Path, PathBuf}};
use syn::{ext::IdentExt, visit::{self, Visit}};

/// The string literals of `source`: the pieces between an opening and a closing quote.
fn quoted(source: &str) -> impl Iterator<Item = &str> {
    source.split('"').skip(1).step_by(2)
}

/// The text of a source file without its unit test modules, which spell options that no parser accepts.
fn without_tests(source: &str) -> String {
    // Each `#[cfg(test)]` module is left out where it stands, and what follows it is kept: a file may hold a test
    // module above production code (the engine's record/run.rs has one above its parsers). A `#[cfg(test)]` on one
    // item (a helper the tests use) leaves the item in. A parser below either would go unchecked otherwise.
    const ATTRIBUTE: &str = "#[cfg(test)]";
    let mut kept = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(found) = rest.find(ATTRIBUTE) {
        let item = rest[found + ATTRIBUTE.len()..].trim_start();
        if ["mod ", "pub mod ", "pub(crate) mod "].iter().any(|start| item.starts_with(start)) {
            kept.push_str(&rest[..found]);
            rest = &item[module_end(item)..];
        } else {
            kept.push_str(&rest[..found + ATTRIBUTE.len()]);
            rest = &rest[found + ATTRIBUTE.len()..];
        }
    }
    kept.push_str(rest);
    kept
}

/// Where the module that `item` starts with ends: after the `;` of a declaration without a body, or after the brace
/// that closes its body. A brace in a string, a character or a comment is not the body's. The end of `item` when
/// the body never closes.
fn module_end(item: &str) -> usize {
    let bytes = item.as_bytes();
    let identifier = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let (mut at, mut depth) = (0, 0usize);
    while at < bytes.len() {
        match bytes[at] {
            b';' if depth == 0 => return at + 1,
            b'{' => depth += 1,
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return at + 1;
                }
            }
            b'/' if bytes.get(at + 1) == Some(&b'/') => {
                at += item[at..].find('\n').unwrap_or(item.len() - at);
                continue;
            }
            b'/' if bytes.get(at + 1) == Some(&b'*') => {
                // (block comments nest)
                let mut open = 1;
                at += 2;
                while at < bytes.len() && open > 0 {
                    if bytes[at] == b'/' && bytes.get(at + 1) == Some(&b'*') {
                        open += 1;
                        at += 2;
                    } else if bytes[at] == b'*' && bytes.get(at + 1) == Some(&b'/') {
                        open -= 1;
                        at += 2;
                    } else {
                        at += 1;
                    }
                }
                continue;
            }
            // A raw string, `r"..."` or `r#"..."#` (also `br`): it ends at its quote and as many `#`
            b'r' if at == 0 || !identifier(bytes[at - 1]) || (bytes[at - 1] == b'b' && (at == 1 || !identifier(bytes[at - 2]))) => {
                let hashes = bytes[at + 1..].iter().take_while(|&&byte| byte == b'#').count();
                if bytes.get(at + 1 + hashes) == Some(&b'"') {
                    let body = at + 2 + hashes;
                    let close = format!("\"{}", "#".repeat(hashes));
                    at = item[body..].find(&close).map_or(item.len(), |end| body + end + close.len());
                    continue;
                }
            }
            b'"' => {
                at += 1;
                while at < bytes.len() && bytes[at] != b'"' {
                    at += if bytes[at] == b'\\' { 2 } else { 1 };
                }
            }
            // A character (`'{'`, `'\\''`), not a lifetime (`'a`)
            b'\'' => {
                if bytes.get(at + 1) == Some(&b'\\') {
                    at += 3;
                    while at < bytes.len() && bytes[at] != b'\'' {
                        at += 1;
                    }
                } else if let Some(character) = item[at + 1..].chars().next()
                    && bytes.get(at + 1 + character.len_utf8()) == Some(&b'\'')
                {
                    at += 1 + character.len_utf8();
                }
            }
            _ => {}
        }
        at += 1;
    }
    item.len()
}

/// The production table of path options, read from the source that checks them.
pub fn path_flags() -> Vec<&'static str> {
    let source = include_str!("../../src/paths.rs");
    let table = source
        .split_once("const PATH_OPTIONS:")
        .unwrap()
        .1
        .split_once("];")
        .unwrap()
        .0;
    quoted(table).collect()
}

/// One profile command's positional inputs: its name, the names of its inputs in order, and how
/// many of them are required.
type PositionalPaths<'a> = (&'a str, Vec<&'a str>, usize);

/// The production table of positional profile paths, read from the source that checks them. Each
/// entry is one line, for example `("diff", &["before", "after"], 2),`.
pub fn positional_paths() -> Vec<PositionalPaths<'static>> {
    read_positional_paths(include_str!("../../src/profile_cli.rs"))
}

/// The table of positional paths in `source`, which may have either kind of line ending: GitHub's
/// Windows runners check the source out with CRLF.
fn read_positional_paths(source: &str) -> Vec<PositionalPaths<'_>> {
    let table = source
        .split_once("const POSITIONAL_PATHS:")
        .unwrap()
        .1
        .split_once("];")
        .unwrap()
        .0;
    // End the table at `];` and let `lines` take the line endings off. Ending it at `\n];` would
    // leave a `\r` after the last entry on a CRLF checkout, and the count would not parse.
    let entries = table
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with('('));
    entries
        .map(|entry| {
            // The command comes first among the strings, then the input names
            let mut strings = quoted(entry);
            let command = strings.next().unwrap();
            let names = strings.collect();
            // The required count follows the names: `&["before", "after"], 2),`
            let required = entry
                .rsplit_once("], ")
                .unwrap()
                .1
                .trim_end_matches("),")
                .parse()
                .unwrap();
            (command, names, required)
        })
        .collect()
}

/// A parser's body, through its closing brace at the same indentation as its declaration.
/// These are ordinary Rust functions; nested blocks close at a deeper indentation.
fn parser_body<'a>(source: &'a str, declaration: &str) -> &'a str {
    let start = source
        .find(declaration)
        .unwrap_or_else(|| panic!("missing parser: {declaration}"));
    let indentation = source[..start].rsplit('\n').next().unwrap();
    assert!(
        indentation.trim().is_empty(),
        "parser declaration must start a line"
    );
    let body = &source[start..];
    let closing = format!("\n{indentation}}}");
    let end = body.find(&closing).expect("parser closing brace") + closing.len();
    &body[..end]
}

/// A fingerprint of `source` that ignores whitespace, so that reformatting a parser does not change
/// it. This is FNV-1a, written out because the standard library's hashers do not promise the same
/// values from one Rust version to the next.
fn parser_fingerprint(source: &str) -> u64 {
    const OFFSET_BASIS: u64 = 0xcbf29ce484222325;
    const PRIME: u64 = 0x100000001b3;
    source
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .fold(OFFSET_BASIS, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(PRIME)
        })
}

/// Which crate a reviewed parser's file is in.
enum Crate {
    /// `r-interface`
    Native,
    /// The pinned engine, which `r-interface` hands the command line on to
    Engine,
}

/// The parsers and dispatchers whose positional inputs were reviewed, as `(crate, file,
/// declaration, fingerprint of the body)`. Positional reads have no option name to discover, so
/// a change to any of these fails the inventory until someone reviews it again. That includes a
/// new command, and a positional read in a parser that used to accept only options.
const REVIEWED_PARSERS: &[(Crate, &str, &str, u64)] = &[
    // Every command it dispatches before the storybook's parser must be in paths.rs COMMANDS
    // (`assert_dispatched_commands_skip_the_project_check`); `cost` only says it was removed. It
    // reads the command's name once more, for `play`'s Studio install under WSL (studio.rs, no path argument), and first hands
    // C++'s operator new and delete to the allocator (mimalloc_cpp_new.cpp), which reads no argument. `viewport-worker`
    // (viewport_worker.rs) takes `--offline` or `--help` and refuses every other word
    (
        Crate::Native,
        "src/main.rs",
        "fn main()",
        0x0702c57843a76055,
    ),
    // `r-interface play` and `r-interface play-standby`: their one positional is the place (a Rojo project file, a folder
    // with a default.project.json, or a place file), read and never written, which startup checks
    // (`assert_startup_checks_the_play_place`); `--out`, `--flags` (where flags' bundles are written), `--replay` (a
    // bundle, read), `--requests` (a Luau module, read), `--boot-ready` (a Luau predicate, read), `--boot-pack` (a
    // cooked `.r-interface-boot` pack, read), `--cook-boot-pack` (a `.r-interface-boot` pack, written), `--standby-app`
    // (the app directory a standby serves, read) and `--snapshot` (a file, or a place's `<place>=<file>`, read),
    // `--play-profile-dir` (a folder profiles are written into, made if missing) and `--play-profile-pc-status` (a JSON
    // file, read) are in PATH_OPTIONS; `--quality`, `--warm-assets`, `--warm-frames`, `--boot-frames`,
    // `--boot-max-frames`, `--play-profile`, `--no-standby` are non-path flags/keys/counts. `r-interface profile replay`'s `--exe` (another build, run) is in PATH_OPTIONS too;
    // its `--out` is the shared one
    // (`--option=value` is two words here; startup's check runs this parser, so both find the same place)
    (
        Crate::Native,
        "src/play/mod.rs",
        "pub fn parse(",
        0xc291182b523ed12f,
    ),
    // `r-interface assets`: its positionals are content URIs, read and never written; it writes only into
    // the state directory, and its one path option, `--repo`, is in PATH_OPTIONS
    (
        Crate::Native,
        "src/download.rs",
        "pub fn cli(",
        0x22d9370b38ae291e,
    ),
    // `r-interface doctor`: no positionals and no path options; it reads the state directory, the Studio
    // install and the worker it finds, and writes nothing
    (
        Crate::Native,
        "src/doctor.rs",
        "pub fn cli(",
        0xde0d326bdd37e192,
    ),
    // `r-interface debug-report`: its positionals are story files, each checked to be a file and passed to a child
    // `render --story`; `--out` (the report it writes) and the project options it passes on are in PATH_OPTIONS
    (
        Crate::Native,
        "src/report.rs",
        "fn parse(",
        0x8d48e364dca1c558,
    ),
    // `r-interface engine-batch` takes no positionals: `--describe` and `--frozen` are flags and `--threads`
    // a count. Its jobs' command lines are checked as `engine` ones are, in both runners (cli.rs `batch`,
    // engine/batch.rs `run_job`)
    (
        Crate::Native,
        "src/engine/cli.rs",
        "pub fn dispatch()",
        0xf90ac591e2f90e6b,
    ),
    (
        Crate::Native,
        "src/engine/cli.rs",
        "pub fn parse(",
        0xaf218de665fd9dcc,
    ),
    (
        Crate::Native,
        "src/serve.rs",
        "pub fn cli(",
        0xd39a72dccd80a020,
    ),
    // `r-interface render --worker` (a flag) reads its renders from stdin, each the words of a render's command
    // line: story_render.rs `worker` checks them with `validate_arguments` before any of it runs, as startup
    // checks a render's own, and has no positionals either. A render's own command line always writes its output
    // folder (`write_outputs` with `Files::All`); only a service request can leave it unwritten (`files`), and names it all the same
    (
        Crate::Native,
        "src/story_render.rs",
        "pub fn cli(",
        0x4daa3c9d31ae6f17,
    ),
    // (a render's own command line, which `cli` hands on)
    (
        Crate::Native,
        "src/story_render.rs",
        "fn one_shot(",
        0x6abb835816be7c1d,
    ),
    (
        Crate::Native,
        "src/story_render.rs",
        "pub fn sequence_cli(",
        0xcbef7054f0e9a36b,
    ),
    (
        Crate::Native,
        "src/story_render.rs",
        "fn profile_options(",
        0xf71d1fb33fefbcae,
    ),
    (
        Crate::Native,
        "src/paths.rs",
        "pub fn record_arguments(",
        0xc16b214c42637362,
    ),
    // `r-interface sweep`, `diff` and `git-ref` read their command line with story_args.rs's parser (cli/r-interface.mjs's
    // rules): words that are no option's value are collected and never read; every path is an option in PATH_OPTIONS
    (
        Crate::Native,
        "src/story_args.rs",
        "pub fn parse(",
        0x8667d47e3059c0c5,
    ),
    (
        Crate::Native,
        "src/sweep.rs",
        "pub fn cli(",
        0x479a189131d984e6,
    ),
    (
        Crate::Native,
        "src/diff.rs",
        "pub fn cli(",
        0xd0b6642e03126f10,
    ),
    (
        Crate::Native,
        "src/gitref.rs",
        "pub fn cli(",
        0x4145c78138b725a8,
    ),
    (
        Crate::Native,
        "src/profile_cli.rs",
        "pub fn diff(",
        0xa04e2145f163600d,
    ),
    (
        Crate::Native,
        "src/profile_cli.rs",
        "pub fn report(",
        0x3687ae561187a244,
    ),
    (
        Crate::Native,
        "src/profile_cli.rs",
        "fn report_arguments(",
        0x6fb1646b54a3a493,
    ),
    (
        Crate::Engine,
        "src/launch/in_project.rs",
        "pub fn parse(",
        0x73d661f9db8ad9ac,
    ),
    // (`--identity <2|4|5>` a number, `--physics on|off` and `--http-enabled true|false` switches,
    // `--unemulated report|error` a name)
    (
        Crate::Engine,
        "src/launch/in_project.rs",
        "pub fn accept(",
        0x69de929adfbb5ba0,
    ),
    // (options alone: `--max-output-bytes` among them, a byte count; `--record-side client:<userId>` a user id;
    // `--receive-buffer`, `--host-clock` and `--mouse` switches)
    (
        Crate::Engine,
        "src/record/run.rs",
        "pub fn parse(",
        0x6d0f2aa0a84cb153,
    ),
    (
        Crate::Engine,
        "src/profiler/diff.rs",
        "pub fn cli(",
        0x44ddbfbed0df0a75,
    ),
    (
        Crate::Engine,
        "src/profiler/diff.rs",
        "pub fn report_cli(",
        0xd1f10c60b3eb93d6,
    ),
    (
        Crate::Engine,
        "profile-view/src/lib.rs",
        "pub fn main(",
        0x579bd64fad9d3b67,
    ),
    (
        Crate::Engine,
        "profile-view/src/cli.rs",
        "pub fn parse(",
        0x94f13f9205e7b0a4,
    ),
];

/// The profile commands' inputs are the only positional paths in the reviewed parsers.
fn assert_profile_commands_are_the_positional_paths() {
    assert_eq!(
        positional_paths(),
        vec![
            ("report", vec!["input"], 1),
            ("diff", vec!["before", "after"], 2),
            ("view", vec!["input", "after"], 1),
            ("render", vec!["input", "after"], 1),
        ]
    );
}

/// The desktop command line is parsed by Clap, which generates its positionals from the
/// declaration. Its one positional is the project folder, which startup checks
/// (`validate_storybook_project`); a new one needs a path check.
fn assert_clap_declares_only_the_project_positional() {
    use clap::CommandFactory;
    let command = NativeOptions::command();
    let positionals: Vec<&str> = command.get_positionals().map(|arg| arg.get_id().as_str()).collect();
    assert_eq!(positionals, ["path"], "classify new desktop positional arguments");
    let startup = include_str!("../../src/paths.rs");
    assert!(startup.contains("validate_storybook_project(&argv).map_err(anyhow::Error::msg)?;"));
}

/// Every reviewed parser still has the body that was reviewed. All that changed are named at once: an engine pin
/// moves several, and a run that named only the first hid the rest until it was updated.
fn assert_reviewed_parsers_are_unchanged() {
    let native = native_dir();
    let engine = engine_dir(packages(native));
    let mut changed = Vec::new();
    for (location, file, declaration, expected) in REVIEWED_PARSERS {
        let root = match location {
            Crate::Native => native,
            Crate::Engine => engine.as_path(),
        };
        let source = std::fs::read_to_string(root.join(file)).unwrap();
        let actual = parser_fingerprint(parser_body(&source, declaration));
        if actual != *expected {
            changed.push(format!("{file}: {declaration} changed; review its positional paths and update their validation and inventory (fingerprint {actual:#018x})"));
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

/// The table above only protects anything if startup runs the check.
fn assert_startup_checks_the_profile_commands() {
    let startup = include_str!("../../src/paths.rs");
    assert!(startup.contains("crate::profile_cli::validate_arguments(command, &argv[3..])"));
}

/// `play`'s place is its only positional path, and startup checks it.
fn assert_startup_checks_the_play_place() {
    let startup = include_str!("../../src/paths.rs");
    assert!(startup.contains("validate_play(&argv[2..])"));
    assert!(include_str!("../../src/lib.rs").contains("initialize_with(#[cfg(feature = \"desktop\")] crate::play::validate_arguments)"));
}

/// The commands `main` dispatches read their own command lines, so the storybook's project check
/// (`validate_storybook_project`) must leave them alone: for a command missing from its list, a
/// blank word such as `--tag ""` is refused as an empty project folder.
fn assert_dispatched_commands_skip_the_project_check() {
    let main = include_str!("../../src/main.rs");
    // The arms of main's command match, one level in from the function body
    let dispatched: Vec<&str> = parser_body(main, "fn main()")
        .lines()
        .filter(|line| line.starts_with("        Some(\""))
        .flat_map(|line| quoted(line.split_once("=>").unwrap().0))
        .collect();
    assert!(dispatched.contains(&"render") && dispatched.contains(&"cost"), "{dispatched:?}");
    let paths = include_str!("../../src/paths.rs");
    let commands: Vec<&str> = quoted(
        paths
            .split_once("const COMMANDS:")
            .unwrap()
            .1
            .split_once("];")
            .unwrap()
            .0,
    )
    .collect();
    for command in dispatched {
        assert!(
            commands.contains(&command),
            "src/paths.rs: COMMANDS lacks {command}, which main dispatches"
        );
    }
}

#[test]
fn every_parser_positional_has_a_path_classification() {
    // The profile and play place paths are the only positional paths. Every other reviewed
    // parser ignores unknown words, rejects them (Clap), or passes them to one of the inventoried
    // parsers.
    assert_profile_commands_are_the_positional_paths();
    assert_clap_declares_only_the_project_positional();
    assert_reviewed_parsers_are_unchanged();
    assert_startup_checks_the_profile_commands();
    assert_startup_checks_the_play_place();
    assert_dispatched_commands_skip_the_project_check();
}

/// Whether a string is spelled as an option.
fn is_option(word: &str) -> bool {
    word.len() > 2 && word.starts_with("--") && word[2..].bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Whether a `#[cfg(...)]` predicate can be active in a non-test build (where neither `test` nor the
/// dev-only `test-support` feature is set). Fails closed (`true`) on anything not proven test-only.
fn cfg_active_in_production(meta: &syn::Meta) -> bool {
    match meta {
        syn::Meta::Path(path) => !path.is_ident("test"),
        syn::Meta::NameValue(nv) if nv.path.is_ident("feature") => !matches!(
            &nv.value,
            syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(name), .. }) if name.value() == "test-support"
        ),
        syn::Meta::List(list) if list.path.is_ident("all") => {
            if let Ok(nested) = list.parse_args_with(syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated) {
                nested.iter().all(cfg_active_in_production)
            } else {
                true
            }
        }
        syn::Meta::List(list) if list.path.is_ident("any") => {
            if let Ok(nested) = list.parse_args_with(syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated) {
                nested.iter().any(cfg_active_in_production)
            } else {
                true
            }
        }
        _ => true,
    }
}

/// Whether an item is compiled only in tests (`#[cfg(test)]` or `#[cfg(feature = "test-support")]`).
fn is_test_only(attributes: &[syn::Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        attribute.path().is_ident("cfg")
            && attribute.parse_args::<syn::Meta>().is_ok_and(|meta| !cfg_active_in_production(&meta))
    })
}

/// The options one source file spells in a string, and the files of the modules it declares. A `#[cfg(test)]` module counts
/// for neither: its options no parser accepts.
struct SourceFile {
    options: BTreeSet<String>,
    /// (with whether a `path` names it: such a file's own modules lie beside it, as a root's do)
    modules: Vec<(PathBuf, bool)>,
    /// The folder of the file
    beside: PathBuf,
    /// The folder of the modules declared where the reader stands: an inline module is a folder deeper
    below: PathBuf,
    inline: usize,
}

impl SourceFile {
    /// Reads `file`. `is_root`: its modules lie beside it, whatever its name is.
    fn read(file: &Path, is_root: bool) -> Self {
        let source = std::fs::read_to_string(file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        let source = syn::parse_file(&source).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        let mut read = Self::new(file, is_root);
        read.visit_file(&source);
        read
    }

    fn new(file: &Path, is_root: bool) -> Self {
        let beside = file.parent().unwrap().to_path_buf();
        let below = if is_root || file.ends_with("mod.rs") { beside.clone() } else { file.with_extension("") };
        Self { options: BTreeSet::new(), modules: Vec::new(), beside, below, inline: 0 }
    }

    /// The options in a macro's or an attribute's tokens, which the parser leaves as they are.
    fn tokens(&mut self, tokens: TokenStream) {
        for token in tokens {
            match token {
                TokenTree::Group(group) => self.tokens(group.stream()),
                TokenTree::Literal(literal) => self.literal(&syn::Lit::new(literal)),
                _ => {}
            }
        }
    }

    fn literal(&mut self, literal: &syn::Lit) {
        let word = match literal {
            syn::Lit::Str(text) => text.value(),
            syn::Lit::ByteStr(text) => String::from_utf8(text.value()).unwrap_or_default(),
            _ => return,
        };
        if is_option(&word) {
            self.options.insert(word);
        }
    }
}

impl<'ast> Visit<'ast> for SourceFile {
    fn visit_item_mod(&mut self, module: &'ast syn::ItemMod) {
        if is_test_only(&module.attrs) {
            return;
        }
        let path = module.attrs.iter().find_map(|attribute| match &attribute.meta {
            syn::Meta::NameValue(syn::MetaNameValue { path, value: syn::Expr::Lit(value), .. }) if path.is_ident("path") => match &value.lit {
                syn::Lit::Str(path) => Some(path.value()),
                _ => None,
            },
            _ => None,
        });
        let name = module.ident.unraw().to_string();
        if module.content.is_some() {
            assert!(path.is_none(), "the folder of an inline module with a path isn't read: {name}");
            self.below.push(name);
            self.inline += 1;
            visit::visit_item_mod(self, module);
            self.inline -= 1;
            self.below.pop();
        } else if let Some(path) = path {
            self.modules.push((if self.inline == 0 { &self.beside } else { &self.below }.join(path), true));
        } else {
            let file = self.below.join(format!("{name}.rs"));
            self.modules.push((if file.exists() { file } else { self.below.join(name).join("mod.rs") }, false));
        }
    }

    fn visit_item_const(&mut self, item: &'ast syn::ItemConst) {
        // The path table cannot count as evidence that a parser accepts an option, or the check could never find an
        // option the table has but the parsers lack.
        if item.ident != "PATH_OPTIONS" {
            visit::visit_item_const(self, item);
        }
    }

    fn visit_lit(&mut self, literal: &'ast syn::Lit) {
        self.literal(literal);
    }

    fn visit_macro(&mut self, call: &'ast syn::Macro) {
        self.tokens(call.tokens.clone());
    }

    fn visit_meta_list(&mut self, list: &'ast syn::MetaList) {
        self.tokens(list.tokens.clone());
    }
}

/// The files that `crates` (the root file of each) are compiled from, outside unit tests, with the options each spells. They
/// are found the way the compiler finds them, by the modules a file declares, so a test file counts for nothing wherever it
/// lies and whatever its name is. A sibling declared with `#[path]` can declare modules beside the root too
/// (`lib_startup.rs` declares launch, `lib_session.rs` declares record/run). Apply the same filter there.
fn compiled_files(crates: impl IntoIterator<Item = PathBuf>, follow: impl Fn(&Path) -> bool) -> BTreeMap<PathBuf, BTreeSet<String>> {
    let mut files = BTreeMap::new();
    let mut open = Vec::new();
    let mut roots: Vec<_> = crates.into_iter().collect();
    while let Some(root) = roots.pop() {
        if files.contains_key(&root) {
            continue;
        }
        let read = SourceFile::read(&root, true);
        for (file, is_root) in read.modules {
            if follow(&file) {
                open.push((file, is_root));
            } else if is_root && file.parent() == root.parent() {
                roots.push(file);
            }
        }
        files.insert(root, read.options);
    }
    while !open.is_empty() {
        open.retain(|(file, _)| !files.contains_key(file));
        // (a parsed file stays on its thread; what it spells and declares leaves it)
        let share = open.len().div_ceil(8).max(1);
        let read: Vec<_> = std::thread::scope(|scope| {
            let threads: Vec<_> = open.chunks(share).map(|part| scope.spawn(|| part.iter().map(|(file, is_root)| SourceFile::read(file, *is_root)).collect::<Vec<_>>())).collect();
            threads.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
        });
        for ((file, _), read) in std::mem::take(&mut open).into_iter().zip(read) {
            open.extend(read.modules);
            files.insert(file, read.options);
        }
    }
    files
}

/// The options of `NativeOptions`. Clap's derive can add options without spelling their flags
/// anywhere in the source.
fn clap_flags(options: &mut BTreeSet<String>) {
    use clap::CommandFactory;
    for arg in NativeOptions::command().get_arguments() {
        if let Some(long) = arg.get_long() {
            options.insert(format!("--{long}"));
        }
        for alias in arg.get_all_aliases().into_iter().flatten() {
            options.insert(format!("--{alias}"));
        }
    }
}

/// The packages cargo resolved for `r-interface`: the pinned engine's among them, so a pin update also updates the
/// inventory. Asked for once: on a busy machine cargo takes some 20 seconds to answer.
fn packages(native: &Path) -> &'static [serde_json::Value] {
    static PACKAGES: std::sync::OnceLock<Vec<serde_json::Value>> = std::sync::OnceLock::new();
    PACKAGES.get_or_init(|| resolved_packages(native))
}

fn resolved_packages(native: &Path) -> Vec<serde_json::Value> {
    let output = std::process::Command::new(env!("CARGO"))
        .current_dir(native)
        .args(["metadata", "--locked", "--format-version", "1"])
        .output_locked()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut metadata: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    match metadata["packages"].take() {
        serde_json::Value::Array(packages) => packages,
        _ => panic!("cargo names no packages"),
    }
}

/// The folder of the pinned engine's source.
fn engine_dir(packages: &[serde_json::Value]) -> PathBuf {
    // The package the `r-engine` dependency names (Cargo.toml's `package = "..."`, else its own name)
    let manifest = native_dir().join("Cargo.toml");
    let engine_package = packages
        .iter()
        .find(|package| package["manifest_path"].as_str().is_some_and(|path| Path::new(path) == manifest))
        .and_then(|root| {
            root["dependencies"].as_array()?.iter().find(|dependency| {
                dependency["rename"] == "r-engine" || (dependency["rename"].is_null() && dependency["name"] == "r-engine")
            })
        })
        .and_then(|dependency| dependency["name"].as_str())
        .unwrap();
    let engine = packages
        .iter()
        .find(|package| package["name"] == engine_package)
        .unwrap();
    Path::new(engine["manifest_path"].as_str().unwrap())
        .parent()
        .unwrap()
        .to_path_buf()
}

/// `path` without its `..`: cargo names the root of a crate as its manifest does, `crates/r-engine-top/../../src/crate_top.rs`.
fn without_steps_up(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        if part == std::path::Component::ParentDir {
            plain.pop();
        } else {
            plain.push(part);
        }
    }
    plain
}

/// The root files of the libraries and programs in `packages` that are compiled from `source`, a folder.
fn crate_roots(packages: &[serde_json::Value], source: &Path) -> Vec<PathBuf> {
    let roots: Vec<_> = packages
        .iter()
        .flat_map(|package| package["targets"].as_array().unwrap())
        .filter(|target| target["kind"].as_array().unwrap().iter().any(|kind| kind == "lib" || kind == "bin"))
        .map(|target| without_steps_up(Path::new(target["src_path"].as_str().unwrap())))
        .filter(|root| root.starts_with(source))
        .collect();
    assert!(!roots.is_empty(), "cargo names no crate in {}", source.display());
    roots
}

/// The options that the pinned engine's launch, recorder and profile commands parse. `r-interface`
/// hands the command line on to them, so they take paths from it too.
fn engine_flags(packages: &[serde_json::Value], options: &mut BTreeSet<String>) {
    let engine = engine_dir(packages);
    let parsers = [
        "src/launch.rs",
        "src/launch/in_project.rs",
        "src/record/run.rs",
        "src/profiler/mod.rs",
        "src/profiler/diff.rs",
    ];
    let source = engine.join("src");
    // (the rest of the engine is some 700 files)
    let areas = ["launch", "record", "profiler"].map(|area| source.join(area));
    let files = compiled_files(crate_roots(packages, &source), |file| areas.iter().any(|area| file.starts_with(area) || file.with_extension("") == *area));
    for file in parsers {
        assert!(files.contains_key(&engine.join(file)), "the engine isn't compiled from {file}: name the file its parser moved to");
    }
    let record = source.join("record");
    for (file, spelled) in files {
        if file.starts_with(&record) || parsers.iter().any(|parser| file == engine.join(parser)) {
            options.extend(spelled);
        }
    }
    // The profile viewer strips the dashes before it matches an option's name, so its names are
    // read from the arms of that match.
    let viewer = std::fs::read_to_string(engine.join("profile-view/src/cli.rs")).unwrap();
    let arms = viewer
        .split_once("match name {")
        .unwrap()
        .1
        .split_once("_ =>")
        .unwrap()
        .0;
    for line in arms.lines() {
        if let Some((arm, _)) = line.split_once("=>") {
            options.extend(quoted(arm).map(|name| format!("--{name}")));
        }
    }
}

/// Parsed options whose value is not a path: numbers, booleans, selectors and labels. The
/// file-or-JSON options (`--controls`, `--context`) are paths, so they are in the production table
/// instead.
const NON_PATH_OPTIONS: &[&str] = &[
    "--play-profile",
    "--all-layers",
    "--app",
    "--assets",
    "--assets-at",
    "--background",
    // (`r-engine run --batch-stream`: a switch; `r-interface record` never reaches the recorder's batch commands)
    "--batch-stream",
    "--benchmark",
    "--boot-frames",
    "--boot-max-frames",
    "--camera",
    "--code",
    "--crop",
    "--cursor",
    "--describe",
    "--device",
    "--dt",
    "--duration",
    "--failed",
    "--filter",
    "--fonts",
    "--format",
    "--fps",
    "--frame-hashes",
    "--frames",
    "--from",
    "--frozen",
    "--fullscreen",
    "--git-ref",
    "--glyph-scale",
    "--gpu",
    "--headless",
    "--help",
    "--host",
    "--host-clock",
    "--http-enabled",
    "--identity",
    "--idle",
    "--isolated",
    "--jobs",
    "--json",
    "--keep",
    "--keys",
    "--latency",
    "--limit",
    "--load-module",
    "--load-string",
    "--margin",
    "--max-output-bytes",
    "--max-script-timeouts",
    "--max-wall-seconds",
    "--maximized",
    "--metric",
    "--mode",
    "--mouse",
    "--native",
    // (r-interface-launch: an options.txt line that turns the app's update swaps off)
    "--no-auto-update",
    "--no-parent-watch",
    "--no-png",
    "--no-service",
    "--no-snapshots",
    // (`play` / `play-standby` / `r-interface-launch`: disable background standby)
    "--no-standby",
    "--no-studio",
    "--no-video",
    "--offline",
    "--pad",
    "--physics",
    "--place-id",
    "--place-name",
    "--placeholders",
    "--player",
    "--port",
    // (r-interface-launch: start the app's previous\ version)
    "--previous",
    "--prints",
    "--preset",
    "--profile",
    "--profile-alloc-step",
    "--profile-counters",
    "--profile-phase",
    "--profile-top",
    "--quality",
    "--quiet",
    "--retries",
    "--roblox-cookie",
    "--rojo-at",
    "--receive-buffer",
    "--record-side",
    // (`assets fetch`: a switch, check cached thumbnails now)
    "--refresh",
    "--render-client",
    "--rotation-clipping",
    "--run-context",
    "--save-frames",
    "--saved-quality",
    "--scale",
    "--scenes",
    "--script-timeout",
    "--seconds",
    "--select",
    "--session",
    "--show-toplevel",
    "--size",
    "--source",
    "--stdin",
    "--story-entry",
    "--streaming",
    "--strict-align",
    "--strict-assets",
    "--studio",
    "--summarize",
    "--tag",
    "--test-hooks",
    "--text-subpixel",
    "--theme",
    "--threads",
    "--time",
    "--timeout",
    "--timing-check",
    "--title",
    "--to",
    "--top",
    "--topbar-inset",
    "--unemulated",
    "--verbose",
    "--verify",
    "--version",
    "--view",
    "--viewport",
    "--views",
    "--vsync",
    "--warm-assets",
    "--warm-frames",
    "--warmup",
    "--worker",
    // (`r-engine run --batch-stream`'s worker count)
    "--workers",
    // (profile replay: flags, no path)
    "--keep-store",
    "--no-seed",
    "--live-downloads",
];

#[test]
fn record_wrapper_paths_and_selectors_stay_distinct() {
    let paths = path_flags();
    for flag in ["--harness", "--client-profile", "--snapshot", "--out"] {
        assert!(paths.contains(&flag) && !NON_PATH_OPTIONS.contains(&flag), "{flag}");
    }
    // The wrapper rejects --identity, but the engine accepts it as a number.
    for flag in ["--mode", "--run-context", "--viewport", "--scale", "--device", "--fps", "--identity"] {
        assert!(NON_PATH_OPTIONS.contains(&flag) && !paths.contains(&flag), "{flag}");
    }
    // These are rejected by Node. Don't pre-approve them as non-paths for a future native parser.
    for flag in [
        "--client-quality", "--device-profile", "--device-input", "--resolution", "--quality-level",
        "--render-quality-level", "--client-fps", "--frame-budget-hz", "--memory-warning-mb",
    ] {
        assert!(!paths.contains(&flag) && !NON_PATH_OPTIONS.contains(&flag), "{flag}");
    }
}

#[test]
fn every_parser_option_has_a_path_classification() {
    let native = native_dir();
    let mut options = BTreeSet::new();
    let packages = packages(native);
    for package in packages {
        if !package["source"].is_null() {
            continue;
        }
        for dep in package["dependencies"].as_array().into_iter().flatten() {
            if dep["kind"].is_null() {
                assert!(
                    !dep["features"].as_array().into_iter().flatten().any(|f| f == "test-support"),
                    "{} enables test-support in a normal dependency on {}",
                    package["name"],
                    dep["name"],
                );
            }
        }
        if let Some(features) = package["features"].as_object() {
            for (name, enabled) in features {
                if name != "test-support" {
                    assert!(
                        !enabled.as_array().into_iter().flatten().any(|f| {
                            f.as_str().is_some_and(|s| s == "test-support" || s.ends_with("/test-support"))
                        }),
                        "{} enables test-support from production feature {name}",
                        package["name"],
                    );
                }
            }
        }
    }
    options.extend(compiled_files(crate_roots(packages, &native.join("src")), |_| true).into_values().flatten());
    clap_flags(&mut options);
    engine_flags(packages, &mut options);

    let paths = path_flags();
    let unclassified: Vec<_> = options
        .iter()
        .filter(|option| {
            !paths.contains(&option.as_str()) && !NON_PATH_OPTIONS.contains(&option.as_str())
        })
        .collect();
    assert!(
        unclassified.is_empty(),
        "unclassified parser options: {unclassified:?}"
    );
    assert!(
        paths.iter().all(|option| options.contains(*option)),
        "path check has an option absent from the parsers"
    );
}

/// How one source file reads the fields of a request or entry.
struct FieldReads {
    file: &'static str,
    /// The text before a field's name: `input["` for `input["out"]`.
    readers: &'static [&'static str],
    /// Fields that are not paths. `argv` is checked as command-line options, `env` is applied by
    /// the startup and child-process defaults (and, for a render request, its request-scoped variables
    /// by the thread that renders: `a_render_request_sets_only_reviewed_variables`), and `sequence` holds
    /// only numbers and flags. `files` is a flag: `false` beside `pixels` leaves the request's `out`, which
    /// is required and checked all the same, unwritten. A batch job's `digest` holds the golden check's
    /// folder names and placeholder texts, which rewrite the strings of the job's scene and are never
    /// opened (engine/golden.rs), and its `timeout` is seconds.
    non_paths: &'static [&'static str],
}

const FIELD_READS: &[FieldReads] = &[
    FieldReads {
        file: "serve.rs",
        readers: &["input[\"", "input.get(\"", "request.query.get(\""],
        non_paths: &[
            "env",
            "argv",
            "png",
            "offline",
            "placeholders",
            "pixels",
            "files",
            "sequence",
            "collect",
        ],
    },
    FieldReads {
        file: "engine/cli.rs",
        readers: &["job[\"", "job.get(\""],
        non_paths: &["argv", "env", "id", "inline", "commands", "dedupScenes", "digest"],
    },
    // The threaded runner reads the same job (its `argv` through cli.rs `job_arguments`, checked there
    // as a serial job's is) and a time limit
    FieldReads {
        file: "engine/batch.rs",
        readers: &["job[\"", "job.get(\""],
        non_paths: &["env", "id", "inline", "commands", "dedupScenes", "digest", "timeout"],
    },
    FieldReads {
        file: "headless.rs",
        readers: &["entry[\"", "entry.get(\""],
        non_paths: &[],
    },
    FieldReads {
        file: "sequence.rs",
        readers: &["value.get(\"", "number(\"", "flag(\""],
        non_paths: &[
            "fps", "from", "frames", "to", "duration", "crop", "pad", "png", "scenes", "video",
            "cursor",
        ],
    },
];

/// Whether `source` checks the path field `field` before it is used. These are the only path
/// fields: the two work endpoints' `out` are counted separately in the test below.
fn is_checked_path_field(file: &str, source: &str, field: &str) -> bool {
    match (file, field) {
        ("serve.rs", "project") => source.contains("validate_path_value(\"project\", project)"),
        ("headless.rs", "scene" | "out") => {
            source.contains("request_path(entry, field)")
                && source.contains("for field in [\"scene\", \"out\"]")
        }
        _ => false,
    }
}

/// The service's endpoints: the `("METHOD", "/path")` arms of its request match.
fn service_endpoints(service: &str) -> BTreeSet<&str> {
    let mut endpoints = BTreeSet::new();
    for (arm, _) in service.lines().filter_map(|line| line.split_once("=>")) {
        let literals: Vec<_> = quoted(arm).collect();
        if let [method, path] = literals[..]
            && method.bytes().all(|byte| byte.is_ascii_uppercase())
            && path.starts_with('/')
        {
            endpoints.insert(path);
        }
    }
    endpoints
}

/// A test module is left out wherever it stands, and the production source around it is read: a parser below a
/// test module is inventoried, whatever braces the module's strings, characters and comments hold.
#[test]
fn source_inventory_leaves_out_test_modules_wherever_they_stand() {
    const SOURCE: &str = concat!(
        "fn first() { let flag = \"--above\"; }\n",
        "#[cfg(test)]\n",
        "mod early_tests {\n",
        "    // a brace in a comment: }\n",
        "    /* and in a block comment: } /* nested } */ } */\n",
        "    const OPEN: char = '{';\n",
        "    const QUOTE: char = '\\'';\n",
        "    fn held<'a>(text: &'a str) -> &'a str { text }\n",
        "    const TEXT: &str = \"--test-only } \\\" }\";\n",
        "    const RAW: &str = r#\"--raw-test-only \" } \"#;\n",
        "    mod inner { const FLAG: &str = \"--inner-test-only\"; }\n",
        "}\n",
        "fn parse() { let flag = \"--below\"; }\n",
        "#[cfg(test)]\n",
        "pub(crate) fn helper() { let flag = \"--helper\"; }\n",
        "#[cfg(test)]\n",
        "mod declared;\n",
        "fn last() { let flag = \"--last\"; }\n",
        "#[cfg(test)]\n",
        "mod tests { const FLAG: &str = \"--late-test-only\"; }\n",
    );
    let expected: BTreeSet<String> = ["--above", "--below", "--helper", "--last"].into_iter().map(str::to_string).collect();
    for ending in ["\n", "\r\n"] {
        let source = SOURCE.replace('\n', ending);
        let mut parsed = SourceFile::new(Path::new("lib.rs"), true);
        parsed.visit_file(&syn::parse_file(&source).unwrap());
        assert_eq!(parsed.options, expected);
        // (what the check of the request fields reads)
        let kept = without_tests(&source);
        assert!(expected.iter().all(|option| kept.contains(option.as_str())) && !kept.contains("test-only"), "{kept}");
    }
    // (a module that never closes takes the rest, as the end of a file's test module does)
    assert_eq!(without_tests("fn a() {}\n#[cfg(test)]\nmod tests { fn b() {"), "fn a() {}\n");
    assert_eq!(without_tests("fn a() {}"), "fn a() {}");
}

/// A file counts by the modules that lead to it from a crate's root, not by its name or place: one that only a test module
/// or another crate's tests declare is left out, one named like a test that production code declares is read.
#[test]
fn source_inventory_follows_the_modules_of_a_crate() {
    let folder = std::env::temp_dir().join(format!("r-interface-inventory-{}", std::process::id()));
    let files = [
        ("lib.rs", "#[path = \"lib_startup.rs\"] mod startup;\n#[path = \"lib_session.rs\"] mod session;\n"),
        ("lib_startup.rs", "pub mod launch;\nmod world;\n"),
        ("launch.rs", "const FLAG: &str = \"--launch\";\n"),
        ("world.rs", "const FLAG: &str = \"--world\";\n"),
        ("lib_session.rs", "pub mod record { pub mod run; }\n"),
        ("crate_engine.rs", "mod record;\npub mod world { mod r#loop; #[path = \"named.rs\"] mod other; }\n#[path = \"away/far.rs\"]\nmod near;\n#[cfg(test)]\nmod tests;\n"),
        ("record/mod.rs", "mod run;\nmod unit_tests;\n#[cfg(test)]\nmod stream_tests;\nfn a() { b(\"--record\", \"two --words\", \"--\"); }\n"),
        ("record/run.rs", "mod warm;\nfn a(b: &str) -> bool { matches!(b, \"--in-macro\" | \"--other\") && b.as_bytes() == b\"--bytes\" }\n"),
        ("record/run/warm.rs", "/// \"--in-a-comment\"\nconst A: &str = \"--warm\";\nconst PATH_OPTIONS: &[&str] = &[\"--in-the-table\"];\n"),
        ("record/unit_tests.rs", "const A: &str = \"--production\";\n"),
        ("world/loop.rs", "const A: &str = \"--loop\";\n"),
        ("world/named.rs", "const A: &str = \"--named\";\n"),
        ("away/far.rs", "mod beside;\n"),
        ("away/beside.rs", "const A: &str = \"--beside\";\n"),
        // Left out: declared by a test module, or by no module of this crate
        ("tests.rs", "const A: &str = \"--exact\";\n"),
        ("record/stream_tests.rs", "const A: &str = \"--nocapture\";\n"),
        ("record/elsewhere.rs", "const A: &str = \"--elsewhere\";\n"),
    ];
    for (name, source) in files {
        let file = folder.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, source).unwrap();
    }
    let compiled = compiled_files([folder.join("crate_engine.rs")], |_| true);
    let split = compiled_files([folder.join("lib.rs")], |file| {
        file == folder.join("launch.rs") || file.starts_with(folder.join("record"))
    });
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(!split.contains_key(&folder.join("world.rs")));
    assert!(split[&folder.join("launch.rs")].contains("--launch"));
    assert!(split[&folder.join("record/run.rs")].contains("--in-macro"));
    assert!(split[&folder.join("record/run/warm.rs")].contains("--warm"));
    assert_eq!(compiled.len(), 9);
    let options: Vec<_> = compiled.into_values().flatten().collect::<BTreeSet<_>>().into_iter().collect();
    assert_eq!(options, ["--beside", "--bytes", "--in-macro", "--loop", "--named", "--other", "--production", "--record", "--warm"]);
}

/// The inventories read production source, and a checkout may give that source either line
/// ending, so each of them must read the same from LF and from CRLF text.
#[test]
fn source_inventory_ignores_line_endings() {
    // A small service with one flag, one endpoint, a parser and a test module to leave out
    const SERVICE: &str = concat!(
        "fn dispatch() {\n",
        "    let flag = \"--offline\";\n",
        "    match request {\n",
        "        (\"GET\", \"/health\") => (),\n",
        "    }\n",
        "}\n",
        "#[cfg(test)]\n",
        "mod tests { const FLAG: &str = \"--test-only\"; }"
    );
    let profile_source = include_str!("../../src/profile_cli.rs").replace("\r\n", "\n");
    let expected_paths = read_positional_paths(&profile_source);
    for ending in ["\n", "\r\n"] {
        // A file may or may not end with a line ending
        for final_ending in [false, true] {
            let mut profile = profile_source.trim_end().replace('\n', ending);
            if final_ending {
                profile.push_str(ending);
            }
            assert_eq!(read_positional_paths(&profile), expected_paths);
        }
        let service = SERVICE.replace('\n', ending);
        assert_eq!(service_endpoints(&service), service_endpoints(SERVICE));
        assert_eq!(
            parser_fingerprint(parser_body(&service, "fn dispatch()")),
            parser_fingerprint(parser_body(SERVICE, "fn dispatch()"))
        );
    }
}

/// Inventories the fields that are read, not a second list of path fields: an added field fails
/// until its classification is reviewed. A path field must be read through `request_path`, or
/// validated before it is converted to a path.
#[test]
fn every_request_field_has_a_path_classification() {
    let native = native_dir();
    for reads in FIELD_READS {
        let source = std::fs::read_to_string(native.join("src").join(reads.file)).unwrap();
        let source = without_tests(&source);
        let source = source.as_str();
        for reader in reads.readers {
            for after_reader in source.split(reader).skip(1) {
                let field = after_reader.split('"').next().unwrap();
                if reads.non_paths.contains(&field) {
                    continue;
                }
                assert!(
                    is_checked_path_field(reads.file, source, field),
                    "{}: unchecked request field {field}",
                    reads.file
                );
            }
        }
    }

    // Both work endpoints must read their required output through the checked path reader.
    let service = include_str!("../../src/serve.rs");
    assert_eq!(service.matches("request_path(input, \"out\")").count(), 2);
    // A new endpoint needs its fields classified above before it can be added here.
    assert_eq!(
        service_endpoints(service),
        BTreeSet::from([
            "/health",
            "/memory",
            "/stories",
            "/render",
            "/sequence",
            "/shutdown"
        ])
    );
}

/// The names in the list `declaration` of `source` (`const NAMES: [&str; 2] = ["A", "B"];`, in Rust or JavaScript).
fn name_list<'a>(source: &'a str, declaration: &str) -> Vec<&'a str> {
    let list = source.split_once(declaration).unwrap_or_else(|| panic!("missing list: {declaration}")).1;
    quoted(list.split_once("];").unwrap().0).collect()
}

/// A render request's `env` may differ from the service's only in variables this crate can hold for the thread that
/// renders (engine/env.rs). Any other name, a state directory or an output file of the engine's (`R_INTERFACE_ENGINE_DUMP`,
/// `R_INTERFACE_LUAU_PROFILE`) among them, is refused before work (409). Two of the reviewed ones name a file, which is read and never
/// written: `R_INTERFACE_CLOCK` (a recorded clock) and `R_INTERFACE_ORDER` (a sibling order), both as the process's own are: an empty one is
/// unset, and one that cannot be read is reported and leaves the run as without it.
#[test]
fn a_render_request_sets_only_reviewed_variables() {
    const REVIEWED: &[&str] = &[
        "R_INTERFACE_CLOCK",
        "R_INTERFACE_LAYOUT_STATS",
        "R_INTERFACE_ORDER",
        "R_INTERFACE_PLAYER",
        "R_INTERFACE_PLAYER_DISPLAY",
        "R_INTERFACE_PLAYER_ID",
        "R_INTERFACE_ROTATION_CLIPPING",
        "R_INTERFACE_VERBOSE",
        "R_INTERFACE_VIEWPORT_QUALITY",
    ];
    let service = include_str!("../../src/serve.rs");
    assert_eq!(name_list(service, "const REQUEST_SCOPED_ENV:"), REVIEWED, "classify a request's new variable");
    // The request is refused unless the variables that differ are all of that list
    let request = parser_body(service, "fn render(self: &Arc<Self>");
    assert!(request.contains(".all(|key| REQUEST_SCOPED_ENV.contains(&key.as_str()));"));
    assert!(request.contains("if !only_scoped {"));
    // and the service asks whether this thread can have their values
    assert!(request.contains("if !job_env.unmet().is_empty() {"));
    // Each is one that a thread can have, not one the process alone has
    let env = include_str!("../../src/engine/env.rs");
    let held: Vec<&str> = [name_list(env, "pub const JOB_SCOPED: &[&str] = &["), name_list(env, "pub const GIVEN: &[&str] = &[")].concat();
    for name in REVIEWED {
        assert!(held.contains(name), "src/engine/env.rs cannot hold {name} for a thread");
    }
    // A sequence takes none of them: its environment is the service's, or it is refused
    assert!(parser_body(service, "fn sequence(self: &Arc<Self>").contains("if env != self.env {"));
    // The Node CLI starts the service without them (cli/client.mjs), so that one request's are not every request's
    let client = include_str!("../../../cli/client.mjs");
    assert_eq!(name_list(client, "const REQUEST_SCOPED_ENV = ["), REVIEWED);
}
