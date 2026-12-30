#!/usr/bin/env node
// Runs r-interface's parity cases that need a Roblox Studio install, on a PC that has one, and writes what they found to
// data/parity/installed.json (installed.mjs), which the parity page counts them from. The page calls this "our own PC": the public run
// can't check these cases. Two kinds of group:
// - docs-<file>: documented cases that need Studio's player scripts or fonts, from their Rust test's records.
// - studio-<area>: the Studio recordings of that area (tools/studio-recordings/) that the public copy can't score, each scene's values
//   where it has text (the public run has no Studio fonts, only open copies that measure some text differently) and its picture where
//   it has one (most of Studio's captures stay in this private repository). They run on the release build this checkout has
//   (native/target/release/r-interface.exe, or R_INTERFACE_BIN), with Studio's own fonts and --pixels, several at once: a minute or two. Without that
//   build or Studio's fonts they are left as they are, and the command says so.
//
//   node tools/parity-page/check-installed.mjs --studio <version>          (the groups that are stale or not recorded yet)
//   node tools/parity-page/check-installed.mjs --studio <version> --all    (every group; --group <id> one)
//   node tools/parity-page/check-installed.mjs --list                      (which groups are current and why others are not; runs nothing)
//   node tools/parity-page/check-installed.mjs --studio <version> --records <dir>   (runs nothing: reads the records a test run already
//       wrote with R_INTERFACE_PARITY_RECORDS=<dir> on this checkout's commit, as a merge train's own run does)
//
// <version> is the installed Studio's, as version() prints it. The checkout must be committed, and r-engine the pinned one
// (native/Cargo.toml), so the file says what ran. R_INTERFACE_CARGO names a program that takes cargo's arguments in its place; they name
// the manifest by its path in the checkout, for a program that builds a copy of it elsewhere.
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { INSTALLED_FILE, SCHEMA, installedGroup, installedProblems, loadInstalled, readInstalled, sourceDigests } from './installed.mjs';
import { SCENE_JOBS, loadPublished, robloxFonts, runScenesApart } from '../studio-recordings/run.mjs';
import { playCategory } from './collect.mjs';
import { hasPlay, play, playProbe } from '../play/run.mjs';
import { loadProbeCapture, loadProbes, probeId, probeNeedsStudio } from '../play/probe-cases.mjs';
import { id as scenarioId, loadScenarios } from '../play/scenarios.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const DOCS = 'native/src/engine/input/docs';

// A group of documented cases: its case file, the helpers it shares with the other groups, and the code its cases run through. The
// input folder's own tests are left out of the code (the case files of every group are there too)
const group = (file, ...code) => [
	{ path: `${DOCS}/${file}.luau` },
	{ path: `${DOCS}/prelude.luau` },
	{ path: 'native/src/engine/input/docs_tests.rs' },
	...code,
];
const INPUT = { path: 'native/src/engine/input', skip: '^docs/|(^|_)tests\\.rs$|^docs_pairs\\.rs$' };
const SESSION = { path: 'native/src/engine/session.rs' };
const PLAY = { path: 'native/src/play', skip: '(^|_)tests\\.rs$' };
const TEXT = [{ path: 'native/src/engine/text', skip: '_tests\\.rs$' }, { path: 'native/src/glyphs.rs' }, { path: 'native/src/glyphs' }];
const RENDER = { path: 'native/src/render', skip: '(^|_)tests\\.rs$' };

// A Studio recordings area's group: its scenes (the area's folder of them), the tool that runs and scores them, and all of
// r-interface's code but its tests, which lays out, measures and draws every scene
export const STUDIO_AREAS = ['ui-draw', 'ui-image', 'ui-layout', 'ui-richtext', 'ui-style', 'ui-text', 'ui-world'];
const studio = (area) => [
	{ path: `data/studio/recordings/${area}` },
	{ path: 'tools/studio-recordings/run.mjs' },
	{ path: 'tools/studio-recordings/text-drawing.mjs' },
	{ path: 'native/build.rs' },
	{ path: 'native/crates/r-interface-raster/build.rs' },
	{ path: 'native/src', skip: '(^|/|_)tests\\.rs$|(^|/)tests/|^engine/input/docs/' },
];

// The Play scenarios and probes that need Studio's player scripts or sound samples, with
// their places, Studio's answers to them, the tool that plays them, and all of r-interface's code but its tests
export const PLAY_GROUP = 'play-studio';
const PLAY_STUDIO = [
	...['scenarios.json', 'scenarios.mjs', 'run.mjs', 'probes.luau', 'studio-probes.luau', 'probe-cases.json', 'probe-cases.mjs', 'probe-setups.luau', 'places'].map((f) => ({ path: `tools/play/${f}` })),
	{ path: 'data/studio/play' },
	{ path: 'native/build.rs' },
	{ path: 'native/crates/r-interface-raster/build.rs' },
	{ path: 'native/src', skip: '(^|/|_)tests\\.rs$|(^|/)tests/|^engine/input/docs/' },
];

// The groups with cases that need an install, each with its test (or, for a Studio recordings area, `area`; for Play's, `play`)
// and its sources
export const GROUPS = {
	'docs-modes': { test: 'camera_and_movement_modes_as_documented', sources: group('modes', INPUT, SESSION, PLAY) },
	'docs-modes_touch': { test: 'touch_camera_and_movement_modes_as_documented', sources: group('modes_touch', INPUT, SESSION, PLAY) },
	// (the key Roblox's camera scripts take)
	'docs-virtual_keys': { test: 'virtual_keys_as_documented', sources: group('virtual_keys', INPUT, SESSION, PLAY) },
	// (a case that compares drawn text in Studio's fonts)
	'docs-gui_effects_api': { test: 'drawn_effects_and_text_as_documented', sources: group('gui_effects_api', ...TEXT, RENDER) },
	// (cases that measure text in Studio's fonts: the removed Enum.Font items, tabs)
	'docs-gui_text_api': { test: 'text_properties_and_fonts_as_documented', sources: group('gui_text_api', ...TEXT) },
	// (a case that reads a sound of Studio's own)
	'docs-audio': { test: 'audio_api_as_documented', sources: group('audio', INPUT, SESSION) },
	...Object.fromEntries(STUDIO_AREAS.map((area) => [`studio-${area}`, { area, sources: studio(area) }])),
	[PLAY_GROUP]: { play: true, sources: PLAY_STUDIO },
};

// The Play cases that need Studio content: `<group>/<name>` of each such scenario and probe
export function playStudioIds(scenarios = loadScenarios(), probes = loadProbes()) {
	return [...scenarios.scenarios.filter((s) => s.needs === 'studio').map(scenarioId), ...probes.filter(probeNeedsStudio).map(probeId)];
}

// Those cases as this run found them, from its Play category (collect.mjs playCategory): { result, note?, numbers? },
// the steps that match of how many, nothing else (no line read in a session). A case with no accepted recording has none: it isn't
// measured whatever this run finds.
export function playCases(category, ids) {
	const want = new Set(ids);
	const cases = {};
	for (const g of category.groups) {
		const key = (c) => `${g.name}/${c.name}`;
		for (const c of g.passing ?? []) if (want.has(key(c))) cases[key(c)] = { result: 'pass' };
		for (const c of g.failing) {
			if (!want.has(key(c))) continue;
			cases[key(c)] = Number.isInteger(c.total) ? { result: 'fail', numbers: { match: c.match, total: c.total, unit: c.unit } } : { result: 'fail', note: c.note };
		}
	}
	return cases;
}

// Plays those cases with Roblox's player scripts or sounds from `content` (a Studio install's content folder) and scores them as the page
// does; the other scenarios and probes are left unplayed (`not played in this run`), which no case of the group reads
export async function playStudio(engine, content, ids = playStudioIds()) {
	const want = new Set(ids);
	const dir = mkdtempSync(join(tmpdir(), 'r-interface-play-studio-'));
	try {
		const probesText = readFileSync(join(ROOT, 'tools', 'play', 'probes.luau'), 'utf8');
		const opts = { engine, robloxContent: content };
		const record = { schema: 1, scenarios: {}, probes: {} };
		const unplayed = { note: 'not played in this run' };
		// (each plays in a process and a folder of its own, and steps its own frames: several go at once)
		const plays = [];
		for (const s of loadScenarios().scenarios) {
			record.scenarios[scenarioId(s)] = unplayed;
			if (want.has(scenarioId(s))) plays.push(async () => (record.scenarios[scenarioId(s)] = await play(s, opts, probesText)));
		}
		const answered = loadProbeCapture()?.probes ?? {};
		for (const p of loadProbes()) {
			if (want.has(probeId(p)) || answered[probeId(p)]) record.probes[probeId(p)] = unplayed;
			if (want.has(probeId(p))) plays.push(async () => (record.probes[probeId(p)] = await playProbe(p, opts, probesText)));
		}
		await Promise.all(Array.from({ length: Math.min(SCENE_JOBS, plays.length) }, async () => {
			while (plays.length) await plays.shift()();
		}));
		writeFileSync(join(dir, 'play.json'), JSON.stringify(record));
		return playCases(playCategory(dir, null, { causes: {} }).category, ids);
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
}

// A scene's case as this run found it: { result: 'pass' | 'fail' | 'not run' | 'unscored', note?, numbers? }, from run.mjs's record of
// its values or its picture; collect.mjs turns a note that says the scene could not be compared into one of the page's reasons. `numbers` are the counts behind it (values or pixels that match, of how many),
// nothing else: no value, pixel or font measure.
export function sceneCase(outcome, unit) {
	if (outcome.notRun) return { result: 'not run', note: outcome.notRun };
	if (outcome.refused) return { result: 'unscored', note: outcome.refused };
	// (a failure to run or draw is kept without its message, which names this PC's paths)
	if (outcome.note) return { result: 'fail', note: /^(r-interface failed|not drawn):/.test(outcome.note) ? outcome.note.split(':')[0] : outcome.note };
	const numbers = { match: outcome.match, total: outcome.total, unit };
	return outcome.match === outcome.total ? { result: 'pass', numbers } : { result: 'fail', numbers };
}

// The cases of a Studio recordings area that the public run can't score, from a run of its scenes: each recorded scene's values
// where it has text, and its picture where it has one. A scene the repository does not publish (`shown(file)` false) has none.
export function studioCases(area, run, published = loadPublished(), shown = () => true) {
	const cases = {};
	for (const { scene, file, data } of published.filter((p) => p.area === area && p.data.recorded && shown(p.file))) {
		const record = run.scenes[`${area}/${scene}`];
		if (!record) throw new Error(`studio-${area}: the run has no scene ${area}/${scene}`);
		if (data.fonts) cases[scene] = sceneCase(record.values, 'values');
		if (data.pixels) cases[`${scene} (pixels)`] = sceneCase(record.pixels, 'pixels');
	}
	return cases;
}

// The release build the Studio recordings groups run on
export const engineBuild = (root = ROOT, env = process.env) => env.R_INTERFACE_BIN ?? join(root, 'native', 'target', 'release', `r-interface${process.platform === 'win32' ? '.exe' : ''}`);
export const SOURCES = Object.fromEntries(Object.entries(GROUPS).map(([id, g]) => [id, g.sources]));

// The commits native/Cargo.toml pins r-engine and r-object at, which every group's record names: a change to either puts it out of
// date (r-object draws Play's world and paces its downloads). A build on another one (a path) has none to name.
export const PINNED = ['r-engine', 'r-object'];
export function enginePin(root = ROOT) {
	const lines = readFileSync(join(root, 'native', 'Cargo.toml'), 'utf8').split(/\r?\n/);
	return Object.fromEntries(PINNED.map((name) => {
		const line = lines.find((l) => l.startsWith(`${name} = `)) ?? '';
		const rev = /\brev = "([0-9a-f]{40})"/.exec(line)?.[1];
		if (!rev) throw new Error(`native/Cargo.toml pins ${name} at no commit`);
		return [name, rev];
	}));
}

// The bytes this repository publishes of a file, where they differ from the checkout's (installed.mjs `publicText`); null: every file
// is published as it is
export const exportedText = async () => null;

// The groups to run: every one, the one asked for, or those with no current record
export function toRun(installed, { all, only } = {}, groups = GROUPS) {
	if (only && !groups[only]) throw new Error(`no group ${only}: ${Object.keys(groups).join(', ')}`);
	return Object.keys(groups).filter((id) => (only ? id === only : all || !installed?.groups[id]));
}

async function main(argv) {
	const opts = {};
	for (let i = 0; i < argv.length; i++) {
		if (argv[i] === '--list' || argv[i] === '--all') opts[argv[i].slice(2)] = true;
		else if (argv[i] === '--studio' || argv[i] === '--group' || argv[i] === '--records') opts[argv[i].slice(2)] = argv[++i];
		else throw new Error(`unknown argument ${argv[i]}`);
	}
	const pins = enginePin();
	const publicText = await exportedText();
	const installed = loadInstalled({ root: ROOT, pins, sources: SOURCES, publicText });
	const run = toRun(installed, { all: opts.all, only: opts.group });
	if (opts.list) {
		for (const [id, g] of Object.entries(installed?.groups ?? {})) console.log(`current: ${id}: ${Object.keys(g.cases).length} cases (Studio ${g.studio}, ${g.date}, ${g.commit.slice(0, 7)})`);
		for (const s of installed?.stale ?? []) console.log(`stale: ${s.group}: ${s.cases.length} cases: ${s.why}`);
		for (const id of run) if (!installed?.stale.some((s) => s.group === id)) console.log(`not recorded: ${id}`);
		return;
	}
	if (!/^\d+\.\d+\.\d+\.\d+$/.test(opts.studio ?? '')) throw new Error('usage: check-installed.mjs --studio <version, such as 0.751.0.7511587> [--all | --group <id>] | --list');
	if (!run.length) return console.log('every group is current');
	const git = (...args) => execFileSync('git', ['-C', ROOT, ...args], { encoding: 'utf8' }).trim();
	const dirty = git('status', '--porcelain', '--', 'native/src', 'native/crates', 'native/build.rs', 'native/Cargo.toml', 'native/Cargo.lock', 'tools/parity-page', 'tools/studio-recordings', 'data/studio/recordings', 'tools/play', 'data/studio/play');
	if (dirty) throw new Error(`commit these first, so the file can name what ran:\n${dirty}`);
	// (a test run that has written its records already: nothing to build or run)
	const given = opts.records ? resolve(opts.records) : null;
	if (given && !existsSync(given)) throw new Error(`no records folder ${given}`);
	const dir = given ?? mkdtempSync(join(tmpdir(), 'r-interface-installed-'));
	try {
		const tests = run.filter((id) => GROUPS[id].test);
		if (!given && tests.length) {
		const cargo = process.env.R_INTERFACE_CARGO;
		const test = ['test', '--release', '--locked', '--no-fail-fast', '--manifest-path', 'native/Cargo.toml', '--lib', '--', ...tests.map((id) => `::${GROUPS[id].test}`)];
		const env = { ...process.env, R_INTERFACE_PARITY_RECORDS: dir };
		const ran = cargo ? spawnSync(`${cargo} ${test.map((a) => JSON.stringify(a)).join(' ')}`, { stdio: 'inherit', shell: true, env, cwd: ROOT }) : spawnSync('cargo', test, { stdio: 'inherit', env, cwd: ROOT });
		// (a case that fails here is a result: its test fails, having recorded its group's cases first. A group whose test recorded
		// nothing did not get that far, and stops the run below)
		if (ran.status !== 0) console.log(`the tests ended with exit ${ran.status}: the cases that fail are written as failing`);
		}
		const from = { root: ROOT, commit: git('rev-parse', 'HEAD'), pins, studio: opts.studio, date: new Date().toISOString().slice(0, 10) };
		// (the groups not run keep their entries, stale ones too, so --list goes on saying why)
		const groups = { ...(readInstalled(ROOT)?.groups ?? {}) };
		// (the Studio recordings groups: their scenes run once, on this checkout's release build, with Studio's fonts and pictures. A run
		// on a test run's records, the merge train's, takes --all for the records it has anyway: a current studio group recorded on this
		// Studio is left as it is there, as its scenes take a minute or more to run)
		const current = (id) => installed?.groups[id]?.studio === opts.studio;
		const areas = run.filter((id) => GROUPS[id].area && !(given && opts.all && current(id)));
		if (areas.length) {
			const engine = engineBuild();
			const fonts = robloxFonts();
			const why = !existsSync(engine) ? `no release build at ${engine} (R_INTERFACE_BIN names another)` : fonts !== 'studio' ? "no Studio fonts here (a Studio install, or its content folder in R_INTERFACE_ROBLOX_CONTENT)" : null;
			if (why) console.log(`${areas.join(', ')}: not run: ${why}; ${areas.length === 1 ? 'it keeps its' : 'they keep their'} entries`);
			else {
				const wanted = new Set(areas.map((id) => GROUPS[id].area));
				const scenes = await runScenesApart(engine, { pixels: true, online: true, only: new Set(loadPublished().filter((p) => wanted.has(p.area)).map((p) => `${p.area}/${p.scene}`)) });
				for (const id of areas) {
					const digests = sourceDigests(ROOT, SOURCES[id], publicText);
					const none = Object.entries(digests).filter(([, digest]) => !digest).map(([path]) => path);
					if (none.length) throw new Error(`${id}: no ${none.join(' or ')}`);
					const shown = (file) => !publicText || publicText(file, readFileSync(join(ROOT, file))) !== null;
					groups[id] = { commit: from.commit, pins, studio: from.studio, date: from.date, sources: digests, cases: studioCases(GROUPS[id].area, scenes, loadPublished(), shown) };
					const cases = Object.values(groups[id].cases);
					console.log(`${id}: ${cases.filter((c) => c.result === 'pass').length} of ${cases.length} pass, ${cases.filter((c) => c.result === 'not run').length} not run`);
				}
			}
		}
		// (Play's: the scenarios and probes that need Roblox's player scripts or sounds, with them from the content folder the Studio recordings
		// groups take their fonts from)
		const plays = run.filter((id) => GROUPS[id].play && !(given && opts.all && current(id)));
		if (plays.length) {
			const engine = engineBuild();
			const content = process.env.R_INTERFACE_ROBLOX_CONTENT;
			const why = !existsSync(engine) ? `no release build at ${engine} (R_INTERFACE_BIN names another)` : !content || robloxFonts() !== 'studio' ? "no Studio content folder in R_INTERFACE_ROBLOX_CONTENT (Roblox's player scripts and sounds come from it)" : !hasPlay(engine) ? `${engine} has no r-interface play` : null;
			if (why) console.log(`${PLAY_GROUP}: not run: ${why}; it keeps its entry`);
			else {
				const digests = sourceDigests(ROOT, SOURCES[PLAY_GROUP], publicText);
				const none = Object.entries(digests).filter(([, digest]) => !digest).map(([path]) => path);
				if (none.length) throw new Error(`${PLAY_GROUP}: no ${none.join(' or ')}`);
				groups[PLAY_GROUP] = { commit: from.commit, pins, studio: from.studio, date: from.date, sources: digests, cases: await playStudio(engine, content) };
				const cases = Object.values(groups[PLAY_GROUP].cases);
				console.log(`${PLAY_GROUP}: ${cases.filter((c) => c.result === 'pass').length} of ${cases.length} pass, ${cases.filter((c) => c.result === 'not run').length} not run`);
			}
		}
		for (const id of tests) {
			const file = join(dir, `${id}.json`);
			if (!existsSync(file)) throw new Error(`${GROUPS[id].test} recorded nothing (it did not build, or stopped before its cases ran): nothing is written`);
			const made = installedGroup(id, JSON.parse(readFileSync(file, 'utf8')), { ...from, sources: SOURCES[id], publicText });
			if (!made) throw new Error(`${id} has no case that needs a Studio install: take it out of GROUPS`);
			groups[id] = made;
			const cases = Object.values(made.cases);
			console.log(`${id}: ${cases.filter((c) => c.result === 'pass').length} of ${cases.length} pass`);
		}
		const data = { schema: SCHEMA, repo: 'r-interface', groups: Object.fromEntries(Object.entries(groups).filter(([id]) => GROUPS[id]).sort(([a], [b]) => (a < b ? -1 : 1))) };
		const problems = installedProblems(data);
		if (problems.length) throw new Error(problems.join('\n'));
		mkdirSync(dirname(join(ROOT, INSTALLED_FILE)), { recursive: true });
		writeFileSync(join(ROOT, INSTALLED_FILE), `${JSON.stringify(data, null, '\t')}\n`);
		console.log(`${INSTALLED_FILE} written; commit it`);
	} finally {
		if (!given) rmSync(dir, { recursive: true, force: true });
	}
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
	main(process.argv.slice(2)).catch((error) => {
		console.error(error.message);
		process.exit(1);
	});
}
