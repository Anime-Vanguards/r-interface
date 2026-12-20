#!/usr/bin/env node
// r-interface's parity data for the parity page (README.md here), from the records CI's Rust tests wrote with
// R_INTERFACE_PARITY_RECORDS set (native/src/parity_record.rs: one <id>.json per group, every case compared and the ones that
// differ from the client, known differences included), and the Play scenarios' record tools/play/run.mjs wrote there as
// play.json (tools/play/README.md).
//
//   node tools/parity-page/collect.mjs --records <dir> --out <parity.json> [--results <results.json>]
//       [--siblings <folder or site>] [--repo <owner/name>] [--commit <sha>]
//
// --repo and --commit default to CI's GITHUB_REPOSITORY and GITHUB_SHA. The tests whose cases need Studio's fonts
// (text measurement) skip on a CI runner and record nothing, so text is not a category here.
//
// Play: a scenario is a case and its steps are its results, each compared with the client's capture
// (data/studio/play/). A step that differs links to the failing cases elsewhere that cause it (tools/play/causes.json),
// on this site or r-engine's or r-object's: --siblings is where their parity.json are (<it>/<repo>/parity.json, a folder or a site;
// by default this owner's GitHub Pages in CI), and a cause that names a case they don't have stops the collect.
//
// What counts as Roblox's answer: a capture counts only when it names an allowed source in its `source` field
// (ALLOWED_SOURCE: a Studio recording through documented APIs, one maintainers made with our own automation tool, or the
// documentation). Every capture taken before that
// rule, in a client session that sent input through VirtualInputManager, has none: its group or scenario is a miss marked
// "not measured" until Studio records it again, however well r-interface agrees with it.
//
// Documented cases: the Rust tests' docs-<file> records (native/src/engine/input/docs_tests.rs), a case per sentence of
// Roblox's documentation, every case by name. API coverage: each data/docs/scope-<area>.json is a category with a case per
// documented member in data/docs/members-<area>.json (tools/parity-page/members.mjs); a member matches only when a
// documented case that names it as its page passes.
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { PROBES_CAPTURE, PROBES_FILE, loadProbeCapture, studioProbes } from '../play/probe-cases.mjs';
import { PLAY_GROUP, SOURCES, enginePin, exportedText } from './check-installed.mjs';
import { loadInstalled, withInstalled } from './installed.mjs';
import { NEEDS as PLAY_NEEDS, captureFile, id, loadCauses, loadScenarios, sameLine, scenarioLine, stepLine } from '../play/scenarios.mjs';
import { membersFileOf, scopeFiles } from './members.mjs';
import { ENGINES, slugs } from './render.mjs';
import { loadPublished } from '../studio-recordings/run.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const CLIENT = /Roblox (\d+\.\d+)\.\S+ client/;
const STUDIO = /Roblox Studio (\d+\.\d+)\./;

// A capture's source that counts as Roblox's answer (a Studio recording through documented APIs, one maintainers made with our
// own automation tool, or the documentation)
export const ALLOWED_SOURCE = /^(studio-public-api|studio-automation|docs) \S/;
// Whether a capture came from our own automation tool. The page says so, and never calls it an ordinary Studio.
const automated = (source) => /^studio-automation \S/.test(source ?? '');
const AUTOMATION_TOOL = 'our own automation tool, which injects code to start and drive Studio and measures only through documented scripting APIs, ordinary input and screen captures';
const automationNote = (count, what) => `${count} of the ${what} here ${count === 1 ? 'was' : 'were'} recorded by maintainers with ${AUTOMATION_TOOL}.`;
export const NOT_MEASURED =
	'not measured: recorded in a Roblox client session that sent input through VirtualInputManager, which is no longer an accepted source; waits for a Studio recording through documented APIs';
const DOCS = "Roblox's documentation (creator-docs)";

// Each category's groups: [record id, name, the client capture it compares with] for a capture's group, [record id, name]
// for a group of documented cases (docs-<file>). A new docs file names its own group, by a marker at its top (README.md
// "Adding a docs file"): don't add its row here. The groups below are the ones from before the markers, kept until the
// branches that still add rows here have landed; `withMarkedGroups` adds the markers' after them.
export const CATEGORIES = [
	{
		id: 'navigation',
		name: 'Gamepad navigation',
		match: 'A press matches when it selects what the client selected; a documented case when it does what the documentation says.',
		groups: [
			['navigation-buttons', 'D-pad presses', 'data/studio/navigation-random-scenes.json'],
			['navigation-stick', 'Thumbstick pushes', 'data/studio/navigation-stick-scenes.json'],
			['docs-navigation', 'As documented'],
		],
	},
	{
		id: 'input-docs',
		name: 'Input as documented',
		match: "A case matches when r-interface does what the sentence of Roblox's documentation it quotes says, or, where a Studio recording through documented APIs answers otherwise, what the recording it names shows.",
		roblox: DOCS,
		groups: [
			['docs-input', 'GUI input, focus and selection'],
			['docs-touch', 'Touch'],
			['docs-gamepads', 'Gamepads and input actions'], ['docs-sensors', 'Motion sensors'],
			['docs-user_input', 'UserInputService, ContextActionService and InputObject'],
			['docs-world_input', 'Tools, click detectors and proximity prompts'],
			['docs-detectors_and_prompts', 'Rules between several detectors and prompts'],
			['docs-input_actions', 'Input actions, contexts and bindings'],
			['docs-devices', 'Gamepad cursor and haptics'],
			['docs-input_service', 'UserInputService, ContextActionService, Mouse and GuiService members'],
			['docs-cursor', 'Cursor images and the selection picture'],
			['docs-keys', 'Keys and gamepad buttons pressed in the window'],
			['docs-virtual_keys', 'Keys sent through UserInputService:CreateVirtualInput()'],
			['docs-input_types', 'Kinds of input, modifier keys and input actions of the mouse'],
			['docs-input_types_touch', 'Kinds of input on a touch device'], ['docs-orientation', 'A phone\'s orientation'],
			['docs-world_objects', 'Prompts, click and drag detectors, tools'],
			['docs-gui_pointer_input', 'GUI pointer input, TextBox focus and action bindings'],
			['docs-touch_and_gui_input', 'Touches and gestures'],
		],
	},
	{
		id: 'play-docs',
		name: 'Play as documented',
		how: [
			"Each case quotes a sentence of Roblox's documentation and passes when r-interface does what it says.",
			"The camera and movement mode cases run with Roblox's own player scripts, which r-interface reads from a Roblox Studio install as it runs. Each of those cases runs on a fresh engine, as the scripts keep what an earlier case did to them.",
			'A machine without a Studio install cannot run them. They are counted from a recorded run on a PC that has one, and marked.',
		],
		match: "A case matches when r-interface does what the sentence of Roblox's documentation it quotes says, or, where a Studio recording through documented APIs answers otherwise, what the recording it names shows.",
		roblox: DOCS,
		groups: [
			['docs-play_defaults', 'Defaults and limits'],
			['docs-characters', 'Players and humanoids'],
			['docs-players', 'Players, starter containers and PlayerGui'],
			['docs-humanoid_camera', 'Humanoid, camera, teleport and VR members'],
			['docs-camera', 'Camera projection and fields of view'],
			['docs-modes', "Camera and movement modes, with Roblox's player scripts"],
			['docs-modes_touch', "Camera and movement modes on a touch device, with Roblox's player scripts"],
			['docs-sound', 'Sound playback'],
			['docs-audio', 'Audio API and sound groups'],
			['docs-teleport', 'Teleport options'],
			['docs-joining', 'Joining, spawning and leaving, server and client'],
			['docs-social', 'Friends, names, avatars and arrivals'],
		],
	},
	{
		id: 'gui-docs',
		name: 'GUI as documented',
		match: "A case matches when r-interface lays out, draws or styles GUI the way the sentence of Roblox's documentation it quotes says, or, where a Studio recording through documented APIs answers otherwise, what the recording it names shows.",
		roblox: DOCS,
		groups: [
			['docs-layout', 'Layout, sizing and constraints'],
			['docs-gui_layout_api', 'GuiObject and GuiBase2d properties'],
			['docs-lists', 'List, grid and table layouts'],
			['docs-pages_and_scrolling', 'Page layouts and scrolling frames'],
			['docs-gui_topbar_api', 'Top bar and screen insets'],
			['docs-gui_safe_area_api', 'Screens with cutouts'],
			['docs-gui_scroll_api', 'ScrollingFrame properties'],
			['docs-text', 'Text and rich text'],
			['docs-gui_text_api', 'Text properties, fonts and TextService'],
			['docs-gui_draw_api', 'Corners, strokes, gradients, images and drawing'],
			['docs-gui_render_api', 'Frames, borders and images as drawn'],
			['docs-gui_effects_api', 'Strokes, gradients, shadows, paths and text as drawn'],
			['docs-gui_containers_api', 'ScreenGui, SurfaceGui, BillboardGui and other containers'],
			['docs-gui_styles_api', 'Style sheets and style rules'],
			['docs-drag', 'Dragging'],
			['docs-gui_drag_api', 'UIDragDetector properties'],
		],
	},
	{
		id: 'input-enums',
		name: 'Input and play enum values',
		match: "An item matches when it exists in r-interface with the value, name and enum Roblox's API reference gives it.",
		roblox: DOCS,
		groups: [['docs-enums', 'Enum items of the input and play APIs']],
	},
];

const readJson = (file) => JSON.parse(readFileSync(file, 'utf8'));

// Where the documented cases' files are: docs/<file>.luau, its group's record docs-<file>
export const DOCS_DIR = 'native/src/engine/input/docs';
// The fields a docs file's marker takes: category= and group= name its group on the page, device=touch runs it on a touch
// device and cases=apart each case in an engine of its own (docs_tests.rs reads these two)
const MARKER_FIELDS = { category: null, group: null, device: ['touch'], cases: ['apart'] };

// A docs file's parity-page marker, `-- parity-page: category=<id> group="<name>" [device=touch] [cases=apart]`, as its fields,
// or null. It must be in the comments at the top of the file, before any code; `file` names it in errors.
export function docsMarker(source, file) {
	let found = null, code = false;
	source.split(/\r?\n/).forEach((line, i) => {
		const m = /^\s*--\s*parity-page\s*:(.*)$/.exec(line);
		if (!m) {
			if (!/^\s*(--.*)?$/.test(line)) code = true;
			return;
		}
		const at = `${file}:${i + 1}`;
		if (code) throw new Error(`collect: ${at}: a parity-page marker goes in the comments at the top of its file, before any code`);
		if (found) throw new Error(`collect: ${at}: a second parity-page marker: a file has one`);
		const fields = {};
		for (const f of m[1].matchAll(/([a-z]+)=(?:"([^"]*)"|([^\s"]+))|(\S+)/g)) {
			const value = f[2] ?? f[3];
			if (f[4] || !(f[1] in MARKER_FIELDS)) throw new Error(`collect: ${at}: a marker takes ${Object.keys(MARKER_FIELDS).map((n) => `${n}=`).join(', ')}, not "${f[0]}"`);
			if (f[1] in fields) throw new Error(`collect: ${at}: ${f[1]}= given twice`);
			if (MARKER_FIELDS[f[1]] && !MARKER_FIELDS[f[1]].includes(value)) throw new Error(`collect: ${at}: ${f[1]}= is ${MARKER_FIELDS[f[1]].join(' or ')}, not ${value}`);
			fields[f[1]] = value;
		}
		for (const name of ['category', 'group']) if (!fields[name]) throw new Error(`collect: ${at}: a marker needs ${name}=`);
		found = fields;
	});
	return found;
}

// The groups the docs files' markers name, by file: { category, group: [record id, name], file }
export function markedGroups(root = ROOT) {
	const dir = join(root, DOCS_DIR);
	if (!existsSync(dir)) return [];
	return readdirSync(dir).filter((f) => f.endsWith('.luau')).sort().flatMap((f) => {
		const source = readFileSync(join(dir, f), 'utf8');
		const fields = source.includes('parity-page') ? docsMarker(source, `${DOCS_DIR}/${f}`) : null;
		return fields ? [{ category: fields.category, group: [`docs-${f.slice(0, -'.luau'.length)}`, fields.group], file: `${DOCS_DIR}/${f}` }] : [];
	});
}

// `categories` with the groups of `marked` added: each category's own groups as they are and in their places, so that a page
// from before the markers reads the same, then its marked ones by file. A group a category lists and a marker names too must
// be in the same category under the same name, and a marker's category must exist: else the collect stops.
export function withMarkedGroups(categories, marked) {
	const listed = new Map(categories.flatMap((cat) => cat.groups.map((g) => [g[0], { category: cat.id, group: g }])));
	const added = new Map(categories.map((cat) => [cat.id, []]));
	for (const m of marked) {
		if (!added.has(m.category)) throw new Error(`collect: ${m.file} names category ${m.category}, which is none of ${[...added.keys()].join(', ')}`);
		const had = listed.get(m.group[0]);
		if (had && (had.category !== m.category || JSON.stringify(had.group) !== JSON.stringify(m.group))) {
			throw new Error(`collect: ${m.group[0]} is ${JSON.stringify(had.group)} in ${had.category} in CATEGORIES and ${JSON.stringify(m.group)} in ${m.category} by ${m.file}'s marker: make them say the same`);
		}
		if (!had) added.get(m.category).push(m.group);
	}
	return categories.map((cat) => (added.get(cat.id).length ? { ...cat, groups: [...cat.groups, ...added.get(cat.id)] } : cat));
}

// A group recorded against a capture that names no allowed source: one case for the whole capture, not measured
function unmeasuredGroup(name, record, capture, taken) {
	const scenes = Array.isArray(taken.scenes) ? ` over ${taken.scenes.length} scenes` : '';
	return { name, total: 1, match: 0, failing: [{ name: `${record.total.toLocaleString('en-US')} results${scenes} (${capture})`, note: NOT_MEASURED, path: capture }], passing: [] };
}

export function recordedCategories(records, { root = ROOT, categories = withMarkedGroups(CATEGORIES, markedGroups(root)), installed = null } = {}) {
	return categories.map((cat) => {
		const clients = new Set();
		let automation = 0;
		const groups = cat.groups.map(([recordId, name, capture]) => {
			const file = join(records, `${recordId}.json`);
			if (!existsSync(file)) throw new Error(`collect: no ${file}: run the Rust tests with R_INTERFACE_PARITY_RECORDS set`);
			const record = withInstalled(readJson(file), recordId, installed);
			const group = { name, total: record.total, match: record.match, failing: record.failing, ...(record.passing ? { passing: record.passing } : {}), ...(record.notRun ? { notRun: record.notRun } : {}) };
			if (!capture) return group;
			const taken = readJson(join(root, capture));
			if (!ALLOWED_SOURCE.test(taken.source ?? '')) return unmeasuredGroup(name, record, capture, taken);
			if (automated(taken.source)) automation++;
			const client = CLIENT.exec(taken.studio ?? '')?.[1];
			if (!client) throw new Error(`collect: ${capture} does not name the Roblox client it was captured in`);
			clients.add(client);
			return group;
		});
		const roblox = cat.roblox ?? (clients.size ? `Roblox ${[...clients].sort().join(' and ')} client` : undefined);
		// (how it is measured: what the category says of itself, then how many of its captures our own automation tool recorded)
		const how = [...(cat.how ?? []), ...(automation ? [automationNote(automation, 'captures')] : [])];
		return { id: cat.id, name: cat.name, match: cat.match, ...(roblox ? { roblox } : {}), ...(how.length ? { how } : {}), groups };
	});
}

// A member's name as the coverage compares it: a method written with a dot (`TextBox.CaptureFocus`) is the same member,
// and an enum item may be named without its `Enum.` prefix (`UIFlexAlignment.Fill`)
export const memberKey = (name) => name.replace(':', '.').replace(/^Enum\./, '');

// Every documented case the Rust tests recorded (docs-*.json), by each member it names (its page and its covers): { page: [{ name, path, line, passed, note }] }
// Records of lookup-table checks (an enum item's Value, Name and EnumType): they score their own row but cover no member in
// an API coverage row, where an item counts only once a behaviour case names it
export const LOOKUP_RECORDS = new Set(['docs-enums']);

export function documentedCases(records, installed = null) {
	const byPage = {};
	const files = existsSync(records) ? readdirSync(records).filter((x) => /^docs-[a-z0-9_-]+\.json$/.test(x) && !LOOKUP_RECORDS.has(x.slice(0, -5))).sort() : [];
	for (const f of files) {
		const raw = readJson(join(records, f));
		const record = withInstalled(raw, f.slice(0, -5), installed);
		// (a case not run here keeps the members its CI record names)
		const away = (record.notRun ?? []).map((u) => ({ ...raw.failing.find((c) => c.name === u.name), notRun: u.reason }));
		for (const [list, passed] of [[record.passing ?? [], true], [record.failing ?? [], false], [away, false]]) {
			for (const c of list) {
				for (const page of new Set([c.page, ...(c.covers ?? [])].filter(Boolean).map(memberKey))) (byPage[page] ??= []).push({ name: c.name, path: c.path, line: c.line, passed, note: c.note, ...(c.installed ? { installed: c.installed } : {}), ...(c.notRun ? { notRun: c.notRun } : {}) });
			}
		}
	}
	return byPage;
}

// The API coverage categories: one per data/docs/scope-<area>.json, a case per documented member. A member listed by two
// groups (in one scope or two) stops the collect, so no member counts twice.
export function coverageCategories(records, { dir, installed = null } = {}) {
	const cases = documentedCases(records, installed);
	const seen = new Map();
	return scopeFiles(dir).map((file) => {
		const scope = readJson(file);
		const membersFile = membersFileOf(file);
		if (!existsSync(membersFile)) throw new Error(`collect: no ${membersFile}: run tools/parity-page/members.mjs`);
		const members = readJson(membersFile);
		const rel = `data/docs/${basename(membersFile)}`;
		if (JSON.stringify(members.groups.map((g) => g.name)) !== JSON.stringify(scope.groups.map((g) => g.name))) {
			throw new Error(`collect: ${rel} does not have ${basename(file)}'s groups: run tools/parity-page/members.mjs`);
		}
		const groups = members.groups.map((g) => {
			const group = { name: g.name, total: 0, match: 0, failing: [], passing: [], notRun: [] };
			for (const member of g.members) {
				const where = `${basename(file)} / ${g.name}`;
				if (seen.has(member)) throw new Error(`collect: ${member} is in ${seen.get(member)} and in ${where}: a member counts in one group only`);
				seen.set(member, where);
				const found = cases[memberKey(member)] ?? [];
				// (a member whose every documented case is not run here is not run here either)
				if (found.length && found.every((c) => c.notRun)) {
					group.notRun.push({ name: member, reason: `its documented case is not run here: ${found[0].notRun}`, path: found[0].path, line: found[0].line });
					continue;
				}
				group.total++;
				// (one CI ran itself before one only a PC with Studio could)
				const pass = found.find((c) => c.passed && !c.installed) ?? found.find((c) => c.passed);
				if (pass) {
					group.match++;
					group.passing.push({ name: member, path: pass.path, line: pass.line, ...(pass.installed ? { installed: pass.installed } : {}) });
				} else if (found.length) {
					const failed = found.find((c) => !c.notRun);
					group.failing.push({ name: member, note: `its documented case fails: ${failed.note ?? 'differs'}`, path: failed.path, line: failed.line });
				} else group.failing.push({ name: member, note: 'no case', path: rel });
			}
			const { notRun, ...rest } = group;
			return notRun.length ? group : rest;
		});
		const { id, name, match, roblox } = scope.category;
		return { id, name, match, roblox: roblox ? `${roblox}, ${members.source}` : `${DOCS}, ${members.source}`, groups: groups.filter((g) => g.total > 0 || g.notRun) };
	});
}

// The three sites' parity data a cause can point into: r-interface's own (being collected) and its siblings', from a folder or a
// site (<source>/<repo>/parity.json)
export async function siblingSites(source) {
	const sites = {};
	for (const engine of ENGINES.filter((e) => e.key !== 'r-interface')) {
		const where = `${String(source).replace(/\/+$/, '')}/${engine.repo}/parity.json`;
		if (!/^https?:\/\//.test(source)) { sites[engine.key] = readJson(where); continue; }
		let last;
		for (let attempt = 0; attempt < 3 && !sites[engine.key]; attempt++) {
			try {
				const response = await fetch(where);
				if (!response.ok) throw new Error(`HTTP ${response.status}`);
				sites[engine.key] = await response.json();
			} catch (error) { last = error; }
		}
		if (!sites[engine.key]) throw new Error(`collect: could not read ${where}: ${last?.message}`);
	}
	return sites;
}

// A cause ({ engine, category, group, case? }) as a link into its site: { site, href, label, failing }. A cause whose
// category, group or case the site doesn't have is a dead link and throws.
export function causeLink(cause, sites) {
	const dead = (what) => new Error(`collect: dead link in tools/play/causes.json: ${cause.engine} has no ${what} (${JSON.stringify(cause)})`);
	const data = sites[cause.engine];
	const cat = data?.categories?.find((c) => c.id === cause.category);
	if (!cat) throw dead(`category ${cause.category}`);
	const index = cat.groups.findIndex((g) => g.name === cause.group);
	if (index < 0) throw dead(`group ${cause.group} in ${cat.id}`);
	const group = cat.groups[index];
	const href = `${cat.id}/${slugs(cat.groups.map((g) => g.name))[index]}/`;
	const label = `${cause.engine} › ${cat.name} › ${group.name}`;
	if (cause.case === undefined) return { site: cause.engine, href, label, failing: group.match < group.total };
	const cases = [...group.failing, ...(group.passing ?? [])];
	const at = cases.findIndex((c) => c.name === cause.case);
	if (at < 0) throw dead(`case ${cause.case} in ${cat.id} / ${group.name}`);
	return { site: cause.engine, href: `${href}#${slugs(cases.map((c) => c.name))[at]}`, label: `${label} › ${cause.case}`, failing: at < group.failing.length };
}

// The Studio probes for Play behaviours no scenario covers (tools/play/studio-probes.luau), a case each. One that Studio has
// answered (data/studio/play/probes.json) matches when r-interface play's line reads as Studio's, as a scenario's step does;
// every other one is a miss.
export { PROBES_FILE, studioProbes };
export const PROBE_QUEUED = 'not measured: a Studio probe is queued for it (tools/play/studio-probes.luau)';
// A scenario or probe that runs Roblox's player scripts needs them from a Studio install, which the public run does not have: it is
// counted as the maintainers' run found it (data/parity/installed.json, group play-studio) while that is current, marked with
// it; else not run here: listed apart from the misses, and not matching in the share
export const PLAY_AWAY = "needs Roblox's player scripts from a Studio install, which this run does not have";

// A case this run could not check (`reason`), counted as the maintainers' run (`installed`, its group `id`, the case's `key` there)
// found it while that is current; else not run here, with why that run has no answer. Returns whether it counted.
export function fromMaintainers(group, { name, key = name, where = {}, reason, installed, id }) {
	const answers = installed?.groups[id];
	const entry = answers?.cases[key];
	if (entry?.result === 'pass' || entry?.result === 'fail') {
		const from = { studio: answers.studio, date: answers.date, commit: answers.commit };
		const n = entry.numbers;
		group.total++;
		if (entry.result === 'pass') { group.match++; (group.passing ??= []).push({ name, ...where, installed: from }); }
		else if (n && Number.isInteger(n.match) && Number.isInteger(n.total) && n.match < n.total) group.failing.push({ name, match: n.match, total: n.total, unit: n.unit, ...where, installed: from });
		else group.failing.push({ name, note: `in the maintainers' run: ${entry.note ?? 'differs'}`, ...where, installed: from });
		return true;
	}
	const stale = installed?.stale?.find((s) => s.group === id);
	const why = entry ? `the maintainers' run could not run it either: ${entry.note}` : stale ? `the maintainers' run is out of date (${stale.why})` : answers ? "the maintainers' run did not record it" : "no maintainers' run has recorded it";
	(group.notRun ??= []).push({ name, reason: `${reason}; ${why}`, ...where });
	return false;
}

// The Play category and its results: a group per scenario group, a case per scenario, a result per step
export function playCategory(records, sites, { scenarios = loadScenarios(), causes = loadCauses(scenarios), root = ROOT, installed = null } = {}) {
	const file = join(records, 'play.json');
	if (!existsSync(file)) throw new Error(`collect: no ${file}: run tools/play/run.mjs`);
	const { scenarios: played = {}, probes: ran = {} } = readJson(file);
	const clients = new Set();
	let automation = 0, maintained = 0;
	const results = {};
	const text = readFileSync(join(root, 'tools', 'play', 'scenarios.json'), 'utf8');
	const away = (group, name, key, where) => {
		group.total--;
		if (fromMaintainers(group, { name, key, where, reason: PLAY_AWAY, installed, id: PLAY_GROUP })) maintained++;
	};
	// (every cause is checked, a failing step or not, so a dead one never waits for its step to fail)
	const links = new Map(Object.entries(causes).flatMap(([key, steps]) => Object.entries(steps).map(([label, list]) => [`${key}\n${label}`, list.map((c) => causeLink(c, sites))])));
	const groups = scenarios.groups.map((name) => ({ name, total: 0, match: 0, failing: [], passing: [] }));
	for (const s of scenarios.scenarios) {
		const group = groups.find((g) => g.name === s.group);
		const where = { path: 'tools/play/scenarios.json', line: scenarioLine(s, text) };
		const run = played[id(s)];
		if (!run) throw new Error(`collect: ${file} has no scenario ${id(s)}: run tools/play/run.mjs on every scenario`);
		// (r-interface's frame against r-object's draws no Roblox answer: it is no parity case, so it is listed unscored)
		if (s.needs === 'r-object') {
			(group.unscored ??= []).push({ name: s.name, reason: "compares r-interface's frame with r-object's, not with Roblox" });
			continue;
		}
		const capture = join(root, captureFile(s));
		if (!existsSync(capture)) throw new Error(`collect: no capture ${captureFile(s)}: the scenarios need a capture on a Roblox client (tools/play/README.md)`);
		const taken = readJson(capture);
		group.total++;
		if (!ALLOWED_SOURCE.test(taken.source ?? '')) { group.failing.push({ name: s.name, note: NOT_MEASURED, ...where }); continue; }
		if (automated(taken.source)) automation++;
		if (run.note === PLAY_NEEDS.studio) { away(group, s.name, id(s), where); continue; }
		if (run.note) { group.failing.push({ name: s.name, note: run.note, ...where }); continue; }
		let truth;
		{
			const client = CLIENT.exec(taken.studio ?? '')?.[1];
			if (!client) throw new Error(`collect: ${captureFile(s)} does not name the Roblox client it was captured in`);
			clients.add(client);
			truth = taken.lines;
			if (!Array.isArray(truth) || truth.length !== s.steps.length || !s.steps.every((step, k) => typeof truth[k] === 'string' && truth[k].startsWith(`${step.label}: `))) {
				throw new Error(`collect: ${captureFile(s)} does not have scenario ${id(s)}'s steps: capture it again`);
			}
		}
		const lines = run.lines ?? s.steps.map((step, k) => (k === 0 ? stepLine(step, run.error ?? 'nothing read') : null));
		const differ = [];
		for (const [k, step] of s.steps.entries()) {
			if (sameLine(truth[k], lines[k], step.tol)) continue;
			// (a step r-interface play never read has no line to blame on a cause: one it never reached, or where it stopped on an
			// error, never got ready, or has no r-interface play at all)
			const read = Boolean(run.lines) && typeof lines[k] === 'string' && !/^(error |never ready: )/.test(lines[k].slice(step.label.length + 2));
			const shown = read ? (links.get(`${id(s)}\n${step.label}`) ?? []).filter((link) => link.failing).map(({ site, href, label }) => ({ site, href, label })) : [];
			differ.push(shown.length ? [k, lines[k] ?? null, shown] : [k, lines[k] ?? null]);
		}
		const match = s.steps.length - differ.length;
		if (differ.length) group.failing.push({ name: s.name, match, total: s.steps.length, unit: 'steps', ...where });
		else { group.match++; group.passing.push({ name: s.name, ...where }); }
		((results[s.group] ??= {}))[s.name] = { lines: truth, differ };
	}
	const probesPath = join(root, PROBES_FILE);
	const casesPath = join(root, 'tools', 'play', 'probe-cases.json');
	const cases = existsSync(casesPath) ? readJson(casesPath) : {};
	const answers = loadProbeCapture(root);
	if (answers && !ALLOWED_SOURCE.test(answers.source ?? '')) throw new Error(`collect: ${PROBES_CAPTURE} names no allowed source`);
	for (const p of existsSync(probesPath) ? studioProbes(readFileSync(probesPath, 'utf8')) : []) {
		const group = groups.find((g) => g.name === p.group);
		if (!group) throw new Error(`collect: ${PROBES_FILE}:${p.line} names the group ${p.group}, which scenarios.json does not have`);
		if ([...group.failing, ...group.passing].some((c) => c.name === p.name)) throw new Error(`collect: ${PROBES_FILE}:${p.line}: ${p.group} already has a case named ${p.name}`);
		group.total++;
		const where = { path: PROBES_FILE, line: p.line };
		const key = `${p.group}/${p.name}`;
		const entry = answers?.probes?.[key];
		const truth = entry?.line;
		if (truth === undefined) { group.failing.push({ name: p.name, note: PROBE_QUEUED, ...where }); continue; }
		const run = ran[key];
		if (!run) throw new Error(`collect: ${file} has no probe ${key}: run tools/play/run.mjs on every recorded probe`);
		// (a probe may name a source of its own, as one our own automation tool recorded does; else the file's)
		const source = entry.source ?? answers.source;
		if (!ALLOWED_SOURCE.test(source ?? '')) { group.failing.push({ name: p.name, note: NOT_MEASURED, ...where }); continue; }
		if (automated(source)) automation++;
		const build = STUDIO.exec(entry.studio ?? answers.studio ?? '')?.[1];
		if (!build) throw new Error(`collect: ${PROBES_CAPTURE}'s ${key} names no Roblox Studio build`);
		clients.add(build);
		if (run.note === PLAY_NEEDS.studio) { away(group, p.name, key, where); continue; }
		if (run.note) { group.failing.push({ name: p.name, note: run.note, ...where }); continue; }
		const ours = run.line ?? `error ${run.error}`;
		const same = sameLine(truth, ours, cases[key]?.tol);
		if (same) { group.match++; group.passing.push({ name: p.name, ...where }); }
		else group.failing.push({ name: p.name, match: 0, total: 1, unit: 'lines', ...where });
		((results[p.group] ??= {}))[p.name] = { lines: [truth], differ: same ? [] : [[0, ours]] };
	}
	const roblox = clients.size ? `Roblox ${[...clients].sort().join(' and ')} client` : 'Roblox client';
	return {
		category: { id: 'play', name: 'Play', match: 'A scenario matches when each of its steps reads as on the client.', roblox, ...(automation || maintained ? { how: [...(automation ? [automationNote(automation, 'measured cases')] : []), ...(maintained ? [`${maintained} cases run Roblox's player scripts, which come only with a Studio install, so this run cannot play them. They are played in the maintainers' run, on a PC with Roblox Studio installed, whose results are committed (data/parity/installed.json: per case whether it matches and how many of its steps do), and are marked with it. They count as that run found them while its record is current: a change to the scenarios, Studio's answers or r-interface's code puts it out of date, and then they are not run here, counted as not matching.`] : [])] } : {}), groups: groups.filter((g) => g.total > 0 || g.unscored || g.notRun) },
		results,
	};
}

// The Studio recordings category (tools/studio-recordings/README.md): a group per area, a case per scene's values and one
// per scene's pixels, each scene's values as its results. A scene with no current recording is a miss with a note: nothing
// counts as a match without Studio's recorded value. A case this run could not check (no Studio fonts, no Studio capture in this
// copy) is counted from the maintainers' run (data/parity/installed.json, group studio-<area>) while that is current, marked
// with it; else it is not run here, a match nor a miss.
// Older text captures that r-interface's text tests (native/tests/text_studio.rs, text_hinted.rs) compare with, each with the
// scene that asks its question again. None names an allowed source (a Studio recording through documented APIs), so each is
// one miss, not measured, until its scene is published; from then on the question is counted once, as that scene in its area
// (a scene whose Studio takes disagree is a miss there, with why), and the capture leaves this group.
export const OLDER_CAPTURES = [
	['data/studio/text-bounds-1.5x.json', 'Text bounds at 1.5x', 'ui-text/text-bounds-grid'],
	['data/studio/text-bounds-linegap-1.5x.json', 'Line gaps at 1.5x', 'ui-text/text-bounds-linegap'],
	['data/studio/text-bounds-linegap-1x.json', 'Line gaps at 1x', 'ui-text/text-bounds-linegap-1x'],
	['data/studio/wrap-1.5x.json', 'Wrapping and TextScaled at 1.5x', 'ui-text/text-wrap-scaled-lineheight'],
	['data/studio/sweep-1.5x.json', 'Font and size sweep at 1.5x', 'ui-text/text-size-device-sweep'],
	['data/studio/ellipsis.json', 'Truncation ellipsis', 'ui-text/text-truncate-ellipsis'],
	['data/studio/dotted-glyphs.json', 'Dotted glyphs', 'ui-text/text-dotted-glyphs'],
];
const OLDER_NOTE = 'not measured: captured before the source rules, with no Studio recording through documented APIs behind it; waits for the harness to record it again';
// The older captures whose question no published scene asks yet, each as a miss
export function olderCaptures(published) {
	const asked = new Set(published.map(({ area, scene }) => `${area}/${scene}`));
	return OLDER_CAPTURES.filter(([, , scene]) => !asked.has(scene)).map(([path, name, scene]) => ({ name, note: `${OLDER_NOTE} (as scene ${scene})`, path }));
}
const STUDIO_AREAS = { 'ui-layout': 'Layout', 'ui-text': 'Text', 'ui-richtext': 'Rich text', 'ui-draw': 'Drawing', 'ui-image': 'Images', 'ui-style': 'Styles', 'ui-world': 'World GUIs' };
export function studioCategory(records, { published = loadPublished(), installed = null } = {}) {
	const file = join(records, 'studio-recordings.json');
	if (!existsSync(file)) throw new Error(`collect: no ${file}: run tools/studio-recordings/run.mjs`);
	const ran = readJson(file).scenes ?? {};
	const versions = new Set();
	let recorded = 0, automation = 0, maintained = 0;
	const groups = new Map();
	const results = {};
	const show = (key, value) => `${key}: ${JSON.stringify(value)}`;
	for (const { area, scene, file: path, data } of published) {
		const name = STUDIO_AREAS[area] ?? area;
		if (!groups.has(name)) groups.set(name, { name, total: 0, match: 0, failing: [], passing: [] });
		const group = groups.get(name);
		const run = ran[`${area}/${scene}`];
		if (!run) throw new Error(`collect: ${file} has no scene ${area}/${scene}: run tools/studio-recordings/run.mjs on every scene`);
		const id = `studio-${area}`;
		const answers = installed?.groups[id];
		const stale = installed?.stale?.find((s) => s.group === id);
		const score = (caseName, outcome, lines) => {
			if (outcome.notRun) {
				const entry = answers?.cases[caseName];
				const from = answers ? { studio: answers.studio, date: answers.date, commit: answers.commit } : null;
				if (entry?.result === 'pass' || entry?.result === 'fail') {
					maintained++;
					group.total++;
					const n = entry.numbers;
					if (entry.result === 'pass') { group.match++; group.passing.push({ name: caseName, path, installed: from }); }
					else if (n && Number.isInteger(n.match) && Number.isInteger(n.total) && n.match < n.total) group.failing.push({ name: caseName, match: n.match, total: n.total, unit: n.unit, path, installed: from });
					else group.failing.push({ name: caseName, note: `in the maintainers' run: ${entry.note ?? 'differs'}`, path, installed: from });
					return;
				}
				if (entry?.result === 'unscored') { (group.unscored ??= []).push({ name: caseName, reason: entry.note }); return; }
				const why = entry ? `the maintainers' run could not run it either: ${entry.note}` : stale ? `the maintainers' run is out of date (${stale.why})` : answers ? "the maintainers' run did not record it" : "no maintainers' run has recorded it";
				(group.notRun ??= []).push({ name: caseName, reason: `${outcome.notRun}; ${why}`, path });
				return;
			}
			group.total++;
			if (outcome.note) { group.failing.push({ name: caseName, note: outcome.note, path }); return; }
			if (outcome.match < outcome.total) group.failing.push({ name: caseName, match: outcome.match, total: outcome.total, unit: outcome.unit, path });
			else { group.match++; group.passing.push({ name: caseName, path }); }
			if (lines) ((results[name] ??= {}))[caseName] = lines;
		};
		if (!data.recorded) {
			score(scene, { note: data.why });
			if (data.wants_pixels) score(`${scene} (pixels)`, { note: data.why });
			continue;
		}
		versions.add(data.recorded.studio);
		recorded++;
		// (our own automation tool's recordings say so: recorded.source "studio-automation <folder>")
		if (automated(data.recorded.source)) automation++;
		const values = run.values ?? { note: run.note ?? 'not run' };
		const unscored = (o) => Boolean(o.note || o.notRun);
		const lines = unscored(values) ? null : { lines: data.rows.map(([key, value]) => show(key, value)), differ: values.differ.map(([i, ours]) => [i, ours === null ? null : show(data.rows[i][0], ours)]) };
		score(scene, unscored(values) ? values : { ...values, unit: 'values' }, lines);
		if (data.pixels || data.wants_pixels) {
			const pixels = run.pixels ?? { note: data.pixels ? 'not run' : 'recorded without its pixels' };
			// (a picture whose text Studio drew the other way than r-interface does can't decide anything: listed, in no count)
			if (pixels.refused) { (group.unscored ??= []).push({ name: `${scene} (pixels)`, reason: pixels.refused }); continue; }
			score(`${scene} (pixels)`, unscored(pixels) ? pixels : { ...pixels, unit: 'pixels' });
		}
	}
	const waiting = olderCaptures(published);
	const older = { name: 'Older text captures', total: waiting.length, match: 0, failing: waiting, passing: [] };
	return {
		category: {
			id: 'studio',
			name: 'Studio recordings',
			match: 'A scene matches when every value it reads (positions, sizes, text bounds and more) is exactly Studio\'s, and its picture when no pixel is more than 2/255 from Studio\'s capture.',
			roblox: versions.size ? [...versions].sort().join(' and ') : 'Roblox Studio',
			how: [
				automation
					? `Each scene is one Luau file that builds an interface from scratch and reads documented properties back. The same file runs in Roblox Studio and in r-interface. ${recorded - automation} of the ${recorded} recorded scenes ran in an ordinary Roblox Studio, driven through its documented MCP server and scripting APIs. Maintainers recorded the other ${automation} with ${AUTOMATION_TOOL}.`
					: 'Each scene is one Luau file that builds an interface from scratch and reads documented properties back. The same file runs in an ordinary Roblox Studio, driven through its documented MCP server and scripting APIs, and in r-interface.',
				'Studio\'s answers are kept with the repository (data/studio/recordings/), each naming the recording it comes from. A value has to be equal at 32-bit float precision, the precision Roblox stores it at.',
				'An ordinary Studio 0.751.630.7511057 drew text on whole pixels on 2026-12-17 and at quarter pixels on 2026-12-16. Each recording session stores which it did, and a picture whose text was drawn the other way than r-interface draws it is listed as not scored, to be recorded again. At device scales 1 and 2, and in a player client, our own automation tool running Studio 0.751\'s client found the same whole pixels. Phones were not checked.',
				'A scene is built one Heartbeat into r-interface\'s run, not before its first frame: a script in a running Studio never reads a value before anything was laid out.',
				'Scenes that are written but not recorded in Studio yet are counted as misses.',
				'A case this run could not check is "not run here": it is listed apart from the misses with what it lacked, and counts as not matching in every share, so it never raises one: a scene with text needs Studio\'s own fonts, and a picture needs Studio\'s capture, which this copy of the repository holds for only some scenes. The public run has open copies of four of Studio\'s fonts (Source Sans Pro, Montserrat, Arimo and Roboto Mono, from github.com/google/fonts at one pinned revision), and they measure some text differently from Studio\'s own files, so it scores no scene with text.',
				`The maintainers run those cases on a PC with Studio installed, with its fonts and every capture, and commit only each case's result and counts (data/parity/installed.json). The page counts a case from that run while the scenes and the code they run through are as that run found them, and marks it with the run's commit and date; once they change, the case is not run here again until the run is repeated, which happens when a change to them lands.${maintained ? ` ${maintained} cases here are from that run.` : ''}`,
				...(older.total ? ['Older text captures that r-interface\'s tests still compare with, taken before these rules, count as misses too: nothing shows they came from an ordinary Studio through documented APIs. Once a scene asks a capture\'s question again in Studio, the capture leaves that group and the question counts once, as the scene.'] : []),
			],
			groups: [...groups.values(), ...(older.total ? [older] : [])],
		},
		results,
	};
}

export async function collect(records, { repo, commit, measured = new Date().toISOString(), siblings, sites } = {}) {
	const version = readJson(join(ROOT, 'package.json')).version ?? null;
	// (the cases that need a Studio install, as a PC with one found them: installed.mjs)
	// (a checkout that cannot tell what it publishes of its files hashes them as they are: a group with such a file is stale there)
	const publicText = await exportedText().catch((error) => (console.log(error.message), null));
	const installed = loadInstalled({ root: ROOT, pins: enginePin(), sources: SOURCES, publicText });
	for (const s of installed?.stale ?? []) {
		console.log(`${s.group}: its record from a PC with Studio is stale (${s.why}), so ${s.cases.length} cases don't count from it:`);
		for (const name of s.cases) console.log(`  ${name}`);
	}
	const categories = recordedCategories(records, { installed });
	const scenarios = loadScenarios();
	const causes = loadCauses(scenarios);
	if (!sites) {
		if (!siblings && Object.keys(causes).length) throw new Error('collect: --siblings (or GITHUB_REPOSITORY_OWNER in CI) is needed to check tools/play/causes.json');
		sites = siblings ? await siblingSites(siblings) : {};
	}
	sites = { ...sites, "r-interface": { categories } };
	const play = playCategory(records, sites, { scenarios, causes, installed });
	categories.push(play.category);
	const studio = studioCategory(records, { installed });
	categories.push(studio.category);
	categories.push(...coverageCategories(records, { installed }));
	const data = { schema: 1, engine: 'r-interface', repo, commit, version, measured, categories };
	// (the results file goes with this commit's data alone: build.mjs refuses any other)
	return { data, results: { schema: 1, engine: 'r-interface', commit, categories: { play: play.results, studio: studio.results } } };
}

async function main(argv) {
	const owner = process.env.GITHUB_REPOSITORY_OWNER;
	const opts = { repo: process.env.GITHUB_REPOSITORY, commit: process.env.GITHUB_SHA, siblings: owner ? `https://${owner.toLowerCase()}.github.io` : undefined };
	for (let i = 0; i < argv.length; i += 2) opts[argv[i].replace(/^--/, '')] = argv[i + 1];
	if (!opts.records || !opts.out || !opts.repo || !opts.commit) throw new Error('usage: collect.mjs --records <dir> --out <parity.json> [--results <results.json>] [--siblings <folder or site>] [--repo <owner/name>] [--commit <sha>]');
	const { data, results } = await collect(opts.records, opts);
	writeFileSync(opts.out, `${JSON.stringify(data, null, '\t')}\n`);
	if (opts.results) writeFileSync(opts.results, `${JSON.stringify(results)}\n`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
	main(process.argv.slice(2)).catch((error) => { console.error(error.message); process.exit(1); });
}
