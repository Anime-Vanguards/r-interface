import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import { Module } from "node:module";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import { emulatorLink } from "../emulator.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const BUILD = pathToFileURL(path.join(HERE, "build.mjs")).href;
const ENGINE = pathToFileURL(path.join(HERE, "..", "..", "cli", "engine.mjs")).href;
const CONFIG = pathToFileURL(path.join(HERE, "config.mjs")).href;

// Runs `code` in a fresh Node with `env` (the state dir is read when the modules load) and returns its JSON line. Its state dir is
// empty, and the only place it looks for a build: the checkout's own .cache can hold a current one.
function inChild(code, env) {
	const state = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-build-off-"));
	try {
		const result = spawnSync(process.execPath, ["--input-type=module", "-e", `import { APP_DIRECTORIES } from ${JSON.stringify(CONFIG)}; APP_DIRECTORIES.length = 1;${code}`], {
			encoding: "utf8",
			env: { ...process.env, R_INTERFACE_BIN: "", R_INTERFACE_STATE_DIR: state, PATH: "", Path: "", ...env },
			timeout: 60_000,
		});
		const line = result.stdout.trim().split(/\r?\n/).pop();
		assert.ok(line, `no output: ${result.stderr}`);
		return JSON.parse(line);
	} finally {
		fs.rmSync(state, { recursive: true, force: true });
	}
}

const report = call => `
	try { await (${call}); console.log(JSON.stringify({ ok: true })); }
	catch (error) { console.log(JSON.stringify({ ok: false, code: error.code ?? null, message: String(error.message) })); }`;

function withNativeSource(source, code) {
	return inChild(`
		import { registerHooks } from "node:module";
		globalThis.fetch = async url => { throw new Error("fetched " + url); };
		registerHooks({
			load(url, context, next) {
				if (!url.endsWith("/native-host/source.mjs")) return next(url, context);
				return { format: "module", shortCircuit: true, source: ${JSON.stringify(source)} };
			},
		});
		const { buildNativeApp } = await import(${JSON.stringify(BUILD)});
		${code}`, { R_INTERFACE_NATIVE_BUILD: "on" });
}

test("--prepare only prepares FreeType, even with builds off", { skip: !Module.registerHooks && "needs Node's module hooks" }, () => {
	const result = withNativeSource(`
		export function prepareNativeSource() { globalThis.preparations++; }
		export function digest() {}
		export function runNativeCommand() { throw new Error("unexpected command"); }
	`, `
		import fs from "node:fs";
		import path from "node:path";
		import { APP_DIRECTORY } from ${JSON.stringify(CONFIG)};
		process.env.R_INTERFACE_NATIVE_BUILD = "off";
		globalThis.preparations = 0;
		const value = await buildNativeApp({ prepareOnly: true });
		console.log(JSON.stringify({ value, preparations, hashed: fs.existsSync(path.join(APP_DIRECTORY, "hash-cache.json")) }));`);
	assert.deepEqual(result, { value: null, preparations: 1, hashed: false });
});

test("the app builds only r-interface with its default features, but --check still tests the workspace", { skip: !Module.registerHooks && "needs Node's module hooks" }, () => {
	// Stop at the first command in each build. The child neither downloads FreeType nor starts Cargo.
	const commands = withNativeSource(`
		export function prepareNativeSource() {}
		export function digest() {}
		export function runNativeCommand(command, args) { throw Object.assign(new Error(), { argv: [command, ...args] }); }
	`, `
		const commands = [];
		for (const options of [{}, { debug: true }, { verifyOnly: true }]) {
			try { await buildNativeApp(options); }
			catch (error) {
				if (!error.argv) throw error;
				commands.push(error.argv);
			}
		}
		console.log(JSON.stringify(commands));`);
	const locked = emulatorLink() ? [] : ["--locked"];
	assert.deepEqual(commands, [
		["cargo", "build", ...locked, "--bin", "r-interface", "--release"],
		["cargo", "build", ...locked, "--bin", "r-interface"],
		["cargo", "test", ...locked],
	]);
});

test("--check retries a doc case change during preparation or the tests", { skip: !Module.registerHooks && "needs Node's module hooks" }, () => {
	// Hide the cases in the child after the first preparation, then restore them during the first test.
	const runs = withNativeSource(`
		export function prepareNativeSource() { globalThis.preparations++; }
		export function digest() {}
		export function runNativeCommand(command, args) { if (args[0] === "test") globalThis.tests++; }
	`, `
		import fs from "node:fs";
		import path from "node:path";
		import { CRATE_DIRECTORY } from ${JSON.stringify(CONFIG)};
		const docs = path.join(CRATE_DIRECTORY, "src/engine/input/docs");
		globalThis.preparations = globalThis.tests = 0;
		const read = fs.readdirSync;
		fs.readdirSync = (dir, ...args) => {
			const entries = read(dir, ...args);
			if (dir === docs && preparations && !tests) return entries.filter(entry => !entry.name.endsWith(".luau"));
			return entries;
		};
		await buildNativeApp({ verifyOnly: true });
		console.log(JSON.stringify({ preparations, tests }));`);
	assert.deepEqual(runs, { preparations: 3, tests: 2 });
});

test("the app skips input doc cases and --check still tracks them", () => {
	const result = inChild(`
		import { appSourceHashes } from ${JSON.stringify(CONFIG)};
		const app = appSourceHashes();
		const check = appSourceHashes({ includeTests: true });
		console.log(JSON.stringify({
			skipped: Object.keys(check).filter(name => !(name in app)).sort(),
			story: app["native/src/engine/story/host.luau"],
			manifest: app["native/crates/r-interface-play/Cargo.toml"],
			glyphs: app["native/crates/r-interface-raster/build.rs"],
		}));`, {});
	const dir = "native/src/engine/input/docs";
	const cases = fs.readdirSync(path.join(HERE, "../..", dir)).filter(name => name.endsWith(".luau"));
	assert.ok(cases.length);
	assert.deepEqual(result.skipped, cases.map(name => dir + "/" + name).sort());
	assert.match(result.story, /^[a-f0-9]{64}$/);
	assert.match(result.manifest, /^[a-f0-9]{64}$/);
	assert.match(result.glyphs, /^[a-f0-9]{64}$/);
});

test("the default app keeps the storybook and profile viewer, while a headless native caller needs neither", () => {
	const manifest = fs.readFileSync(path.join(HERE, "../../native/Cargo.toml"), "utf8");
	const features = name => new RegExp(`^${name}\\s*=\\s*\\[([^\\]]*)\\]`, "m").exec(manifest)?.[1];
	assert.match(features("default"), /"desktop"/);
	const desktop = features("desktop");
	assert.match(desktop, /"native"/);
	for (const viewer of [/"dep:eframe"/, /"dep:r-engine-profile-view"/]) {
		assert.match(desktop, viewer);
		assert.doesNotMatch(features("native"), viewer);
	}
});

test("R_INTERFACE_NATIVE_BUILD=off refuses the native app's and the web module's builds before any cargo runs, naming R_INTERFACE_BIN and the hint", () => {
	const env = { R_INTERFACE_NATIVE_BUILD: "off", R_INTERFACE_NATIVE_BUILD_HINT: "Builds on this machine run through the shared build service." };
	// PATH is empty in the child: a cargo it tried to start would fail with another error than this one
	const engine = inChild(`import { ensureEngine } from ${JSON.stringify(ENGINE)};${report("ensureEngine()")}`, env);
	assert.equal(engine.ok, false);
	assert.equal(engine.code, "R_INTERFACE_NATIVE_BUILD_OFF", engine.message);
	assert.match(engine.message, /^The native engine is not built for these sources, and R_INTERFACE_NATIVE_BUILD=off turns building off here\. Point R_INTERFACE_BIN at a built r-interface executable/);
	assert.match(engine.message, /\nBuilds on this machine run through the shared build service\.$/);
	const app = inChild(`import { buildNativeApp } from ${JSON.stringify(BUILD)};${report("buildNativeApp({ stdio: 'ignore' })")}`, env);
	assert.equal(app.code, "R_INTERFACE_NATIVE_BUILD_OFF", app.message);
	// (nor is anything fetched for a build that will not run)
	const early = inChild(`import fs from "node:fs"; import { SOURCE_DIRECTORY } from ${JSON.stringify(CONFIG)}; import { buildNativeApp } from ${JSON.stringify(BUILD)}; globalThis.fetch = async url => { throw new Error("fetched " + url); };
		try { await buildNativeApp({ stdio: "ignore" }); } catch (error) { console.log(JSON.stringify({ code: error.code ?? null, message: String(error.message), source: fs.existsSync(SOURCE_DIRECTORY) })); }`, env);
	assert.deepEqual([early.code, early.source], ["R_INTERFACE_NATIVE_BUILD_OFF", false], early.message);
	const web = inChild(`import { buildWebModule } from ${JSON.stringify(BUILD)};${report("buildWebModule({ stdio: 'ignore' })")}`, { ...env, EMSDK: "" });
	assert.equal(web.code, "R_INTERFACE_NATIVE_BUILD_OFF", web.message);
	assert.match(web.message, /^The web module is not built/);
});

test("without R_INTERFACE_NATIVE_BUILD=off nothing is refused: any other value, or none, builds as before", async () => {
	const { nativeBuildRefusal } = await import(BUILD);
	const saved = process.env.R_INTERFACE_NATIVE_BUILD;
	try {
		for (const value of [undefined, "", "on", "0", "false"]) {
			if (value === undefined) delete process.env.R_INTERFACE_NATIVE_BUILD;
			else process.env.R_INTERFACE_NATIVE_BUILD = value;
			assert.equal(nativeBuildRefusal(), null, String(value));
		}
		process.env.R_INTERFACE_NATIVE_BUILD = "OFF";
		assert.equal(nativeBuildRefusal()?.code, "R_INTERFACE_NATIVE_BUILD_OFF", "the value is read case-insensitively");
	} finally {
		if (saved === undefined) delete process.env.R_INTERFACE_NATIVE_BUILD;
		else process.env.R_INTERFACE_NATIVE_BUILD = saved;
	}
});
