// tools/emulator.mjs pin: r-interface's own r-object-archive entry follows the reader the pinned engine reads archives
// with, and this checkout's does; a pin with --url moves the entries on the engine's repository
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { ROOT, archiveReaderWithEngine, dependency, emulatorLink, emulatorSourceFiles, engineHasCommit, movedRepository, pinnedCommit } from "../emulator.mjs";

const OLD = "1".repeat(40);
const NEW = "2".repeat(40);
const ENGINE = "e".repeat(40);
const URL = "https://example.test/renderer";

// A manifest whose dependencies are named after their packages, or (`aliases`) name other packages
const manifest = (rev, { aliases = false, url = URL } = {}) => [
	"[dependencies]",
	`r-engine = { ${aliases ? 'package = "engine-crate", ' : ""}git = "https://example.test/engine", rev = "${ENGINE}", default-features = false }`,
	"# the archive reader, at the commit the engine depends on",
	`r-object-archive = { ${aliases ? 'package = "archive-crate", ' : ""}git = "${url}", rev = "${rev}" }`,
	'rustc-hash = "=2.1.3"',
	"",
].join("\n");
const RENDERER = "3".repeat(40);
const archive = (rev, url = URL) => `git+${url}?rev=${rev}#${rev}`;
// A settled lock: the reader at each commit (the engine's first), and the engine's package depending on its own; the
// lock names a dependency by its name alone while one package has it, else with its version and source
const locked = (engine, ...others) => lockOf({ engine, others });
function lockOf({ engine, others = [], enginePackage = "r-engine", readerPackage = "r-object-archive", url = URL }) {
	const revs = [...new Set([engine, ...others])];
	const reader = revs.length === 1 ? readerPackage : `${readerPackage} 0.10.0 (${archive(engine, url)})`;
	return [
		...revs.map(rev => ["[[package]]", `name = "${readerPackage}"`, 'version = "0.10.0"', `source = "${archive(rev, url)}"`, "dependencies = [", ' "blake3",', "]", ""].join("\n")),
		["[[package]]", `name = "${enginePackage}"`, 'version = "0.19.0"', `source = "git+https://example.test/engine?rev=${ENGINE}#${ENGINE}"`, "dependencies = [", ` "${reader}",`, ' "rustc-hash",', "]", ""].join("\n"),
		["[[package]]", 'name = "r-object-mesh"', 'version = "0.10.0"', `source = "${archive(revs.at(-1), url)}"`, ""].join("\n"),
	].join("\n");
}

// A dependency line: its URL, commit and package (its own name unless it names another)
assert.deepEqual(dependency(manifest(OLD), "r-object-archive"), { line: `r-object-archive = { git = "${URL}", rev = "${OLD}" }`, url: URL, rev: OLD, package: "r-object-archive" });
assert.equal(dependency(manifest(OLD, { aliases: true }), "r-engine").package, "engine-crate");
assert.equal(dependency(manifest(OLD), "r-object"), null);

// The engine reads with the commit the manifest names: nothing to move
assert.equal(archiveReaderWithEngine(manifest(OLD), locked(OLD)), null);

// A pin moved the engine to one that reads with another commit: the lock names both, and the manifest follows
const moved = archiveReaderWithEngine(manifest(OLD), locked(NEW, OLD));
assert.deepEqual({ from: moved.from, to: moved.to }, { from: OLD, to: NEW });
assert.equal(moved.manifest, manifest(NEW), "only the entry's commit changes");
assert.equal(archiveReaderWithEngine(moved.manifest, locked(NEW)), null, "and the next settle has one commit");

// (a lock with Windows line endings reads the same)
assert.equal(archiveReaderWithEngine(manifest(OLD), locked(NEW, OLD).replaceAll("\n", "\r\n")).to, NEW);

// A manifest that does not depend on the reader itself is left alone
assert.equal(archiveReaderWithEngine(manifest(OLD).replace(/^r-object-archive.*\n/m, ""), locked(NEW)), null);

// Dependencies that name other packages: the lock's names are the packages', and only the commit moves
{
	const old = lockOf({ engine: OLD, enginePackage: "engine-crate", readerPackage: "archive-crate" });
	const both = lockOf({ engine: NEW, others: [OLD], enginePackage: "engine-crate", readerPackage: "archive-crate" });
	assert.equal(archiveReaderWithEngine(manifest(OLD, { aliases: true }), old), null);
	assert.equal(archiveReaderWithEngine(manifest(OLD, { aliases: true }), both).manifest, manifest(NEW, { aliases: true }));
}

// An engine that moved to the renamed reader (its own name, another repository) takes the manifest's entry with it
{
	const MOVED = "https://example.test/renamed-renderer";
	const lock = lockOf({ engine: NEW, enginePackage: "engine-crate", url: MOVED }) + "\n" + lockOf({ engine: OLD, readerPackage: "archive-crate" }).split("\n\n")[0];
	const followed = archiveReaderWithEngine(manifest(OLD, { aliases: true }), lock);
	assert.deepEqual({ from: followed.from, to: followed.to }, { from: OLD, to: NEW });
	assert.equal(dependency(followed.manifest, "r-object-archive").line, `r-object-archive = { git = "${MOVED}", rev = "${NEW}" }`);
}

// --url: every entry on the engine's repository takes the new URL, and the engine and its viewer the new commit's
// package names (a package named as its key drops the alias)
{
	const before = [
		`r-engine = { package = "old-engine", git = "https://example.test/engine", rev = "${ENGINE}", default-features = false }`,
		`r-engine-profile-view = { package = "old-viewer", git = "https://example.test/engine", rev = "${ENGINE}", optional = true }`,
		"[patch.crates-io]",
		`luau0-src = { git = "https://example.test/engine", rev = "${ENGINE}" }`,
		"",
	].join("\n");
	assert.equal(movedRepository(before, "https://example.test/engine", "https://example.test/r-engine", { "r-engine": "r-engine", "r-engine-profile-view": "new-viewer" }), [
		`r-engine = { git = "https://example.test/r-engine", rev = "${ENGINE}", default-features = false }`,
		`r-engine-profile-view = { package = "new-viewer", git = "https://example.test/r-engine", rev = "${ENGINE}", optional = true }`,
		"[patch.crates-io]",
		`luau0-src = { git = "https://example.test/r-engine", rev = "${ENGINE}" }`,
		"",
	].join("\n"));
}

// All five sources follow one repository and commit, including the binding used for test assertions.
{
	const pins = ["r-engine", "r-engine-luau", "r-engine-profile-view", "luau0-src", "ustr"].map(key => `${key} = { git = "${URL}", rev = "${ENGINE}" }`).join("\n");
	assert.equal(pinnedCommit(pins), ENGINE);
	assert.throws(() => pinnedCommit(pins.replace(`r-engine-luau = { git = "${URL}"`, 'r-engine-luau = { git = "elsewhere"')), /r-engine-luau/);
	assert.throws(() => pinnedCommit(pins.replaceAll(`luau0-src = { git = "${URL}", rev = "${ENGINE}"`, `luau0-src = { git = "${URL}", rev = "${OLD}"`)), /luau0-src/);
	assert.throws(() => pinnedCommit(pins.replaceAll(`ustr = { git = "${URL}", rev = "${ENGINE}"`, `ustr = { git = "${URL}", rev = "${OLD}"`)), /ustr/);
}

// The renderer `r-interface play` draws with brings the reader at a commit of its own: the engine's is still the one followed
const third = archiveReaderWithEngine(manifest(OLD), locked(NEW, OLD, RENDERER));
assert.deepEqual({ from: third.from, to: third.to }, { from: OLD, to: NEW });
assert.equal(archiveReaderWithEngine(manifest(OLD), locked(OLD, RENDERER)), null, "and agreeing with the engine is left alone");

// Cargo can omit the resolved hash from the dependency while keeping it on the package.
const qualified = locked(NEW, OLD, RENDERER).replace(`#${NEW})`, ")");
assert.equal(archiveReaderWithEngine(manifest(OLD), qualified).manifest, manifest(NEW));
assert.throws(() => archiveReaderWithEngine(manifest(OLD), qualified.replace(`rev=${NEW})`, `rev=${ENGINE})`)), /matches 0 r-object-archive packages/);
assert.throws(() => archiveReaderWithEngine(manifest(OLD), qualified.replace(`rev=${OLD}#`, `rev=${NEW}#`)), /matches 2 r-object-archive packages/);

// An engine that depends on no reader leaves the manifest alone; one whose reader the lock lacks is an error
assert.equal(archiveReaderWithEngine(manifest(OLD), locked(OLD).replace(/^ "r-object-archive",\n/m, "")), null);
assert.throws(() => archiveReaderWithEngine(manifest(OLD), locked(NEW, OLD).replace(`rev=${NEW}#${NEW}"\n`, `rev=${RENDERER}#${RENDERER}"\n`)), /matches 0 r-object-archive packages/);

// A pin takes only a commit on a branch of the engine's repository: a mistyped hash is refused, asked of a checkout of it or
// of its URL alone
{
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-pin-test-"));
	try {
		const run = (cwd, ...args) => {
			const result = spawnSync("git", ["-C", cwd, ...args], { encoding: "utf8" });
			assert.equal(result.status, 0, `git ${args.join(" ")}: ${result.stderr}`);
			return result.stdout.trim();
		};
		const engine = path.join(dir, "engine");
		fs.mkdirSync(engine);
		run(engine, "init", "-q");
		run(engine, "-c", "user.name=r-interface-test", "-c", "user.email=r-interface-test", "commit", "-q", "--allow-empty", "-m", "one");
		run(engine, "config", "uploadpack.allowAnySHA1InWant", "true");
		run(engine, "config", "uploadpack.allowFilter", "true");
		const rev = run(engine, "rev-parse", "HEAD");
		const typo = rev.slice(0, 39) + (rev.endsWith("0") ? "1" : "0");
		const checkout = path.join(dir, "checkout");
		run(dir, "clone", "-q", engine, checkout);
		assert.equal(engineHasCommit(rev, { checkout }), true);
		assert.equal(engineHasCommit(typo, { checkout }), false, "a mistyped hash, asked of a checkout");
		assert.equal(engineHasCommit(rev, { checkout: null, url: engine }), true);
		assert.equal(engineHasCommit(typo, { checkout: null, url: engine }), false, "a mistyped hash, asked of the URL");
	} finally {
		fs.rmSync(dir, { recursive: true, force: true });
	}
}

// A linked engine's crates count as its sources: an edit to one's manifest or build script makes the binary out of date
{
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-linked-"));
	try {
		for (const file of ["Cargo.toml", "src/lib.rs", "crates/part/Cargo.toml", "crates/part/build.rs", "vendor/lune-roblox/src/lib.rs", "vendor/luau0-src/VM.cpp", "vendor/ustr/src/lib.rs", "docs/notes.md"]) {
			fs.mkdirSync(path.dirname(path.join(dir, file)), { recursive: true });
			fs.writeFileSync(path.join(dir, file), "");
		}
		assert.deepEqual(emulatorSourceFiles(dir), ["Cargo.toml", "src/lib.rs", "crates/part/Cargo.toml", "crates/part/build.rs", "vendor/lune-roblox/src/lib.rs", "vendor/luau0-src/VM.cpp", "vendor/ustr/src/lib.rs"]);
	} finally {
		fs.rmSync(dir, { recursive: true, force: true });
	}
}

// This checkout: the reader r-interface depends on is the one its pinned engine reads with. (A linked checkout is whatever
// is being worked on there; the pin that ends the link settles it.)
if (!emulatorLink()) {
	const here = archiveReaderWithEngine(fs.readFileSync(path.join(ROOT, "native/Cargo.toml"), "utf8"), fs.readFileSync(path.join(ROOT, "native/Cargo.lock"), "utf8"));
	assert.ok(!here, here && `native/Cargo.toml has r-object-archive at ${here.from.slice(0, 12)} and the pinned engine reads archives with ${here.to.slice(0, 12)}: node tools/emulator.mjs pin ${pinnedCommit()} moves it`);
}

console.log("emulator pin: ok");
