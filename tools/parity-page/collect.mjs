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
// Every case ends in one of the page's states, and one that isn't measured gives a reason from states.mjs's list (FORMAT.md): the free texts
// the tools write are turned into those reasons here, and a text no rule knows stops the collect.
//
// Play: a scenario is a case and its steps are its results, each compared with Roblox's own recording
// (data/studio/play/). A step that differs links to the cases elsewhere that cause it (tools/play/causes.json),
// on this site or r-engine's or r-object's: --siblings is where their parity.json are (<it>/<repo>/parity.json, a folder or a site;
// by default this owner's GitHub Pages in CI), and a cause that names a case they don't have stops the collect.
//
// What counts as Roblox's answer: a recording counts only when it names an allowed source in its `source` field
// (ALLOWED_SOURCE: a Studio recording through documented APIs, one maintainers made with our own automation tool, or the
// documentation). A recording from before that rule has none: its group or scenario isn't measured until Studio records it
// again, however well r-interface agrees with it.
//
// Documented cases: the Rust tests' docs-<file> records (native/src/engine/input/docs_tests.rs), a case per sentence of
// Roblox's documentation, every case by name. Documented members: each data/docs/scope-<area>.json is a category with a case per
// documented member in data/docs/members-<area>.json (tools/parity-page/members.mjs); a member matches only when a
// documented case that names it as its page matches, and isn't measured when no case names it.
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { PROBES_CAPTURE, PROBES_FILE, loadProbeCapture, studioProbes } from '../play/probe-cases.mjs';
import { PLAY_GROUP, SOURCES, enginePin, exportedText } from './check-installed.mjs';
import { OUT_OF_DATE, loadInstalled, withInstalled } from './installed.mjs';
import { NEEDS as PLAY_NEEDS, captureFile, id, loadCauses, loadScenarios, sameLine, scenarioLine, stepLine } from '../play/scenarios.mjs';
import { membersFileOf, scopeFiles } from './members.mjs';
import { ENGINES, SCHEMA, caseAnchors, slugs } from './render.mjs';
import { automationNote, notApplicable, notMeasured } from './states.mjs';
import { NOT_RUN, loadPublished } from '../studio-recordings/run.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const CLIENT = /Roblox (\d+\.\d+)\.\S+ client/;
const STUDIO = /Roblox Studio (\d+\.\d+)\./;

// A capture's source that counts as Roblox's answer (a Studio recording through documented APIs, one maintainers made with our
// own automation tool, or the documentation)
export const ALLOWED_SOURCE = /^(studio-public-api|studio-automation|docs) \S/;
// Whether a recording came from our own automation tool. The page says so, and never calls it an unmodified Studio's.
const automated = (source) => /^studio-automation \S/.test(source ?? '');
const DOCS = "Roblox's documentation";
const OWN_PC = 'need files from a Roblox Studio install. We check those on our own PC, which has one.';
const DOCUMENTED = "Each case quotes a sentence of Roblox's documentation and matches when r-interface does what it says. Where a recording of Roblox Studio shows something else, the case follows the recording.";

// Each category's groups: [record id, name, the recording it compares with] for a recording's group, [record id, name]
// for a group of documented cases (docs-<file>). A new docs file names its own group, by a marker at its top (README.md
// "Adding a docs file"): don't add its row here. The groups below are the ones from before the markers, kept until the
// branches that still add rows here have landed; `withMarkedGroups` adds the markers' after them.
export const CATEGORIES = [
	{
		id: 'navigation',
		name: 'Gamepad navigation',
		match: 'Gamepad presses r-interface handles the same as Roblox.',
		how: ['A press matches when it selects what Roblox selected.', DOCUMENTED],
		groups: [
			['navigation-buttons', 'D-pad presses', 'data/studio/navigation-random-scenes.json'],
			['navigation-stick', 'Thumbstick pushes', 'data/studio/navigation-stick-scenes.json'],
			['docs-navigation', 'As documented'],
		],
	},
	{
		id: 'input-docs',
		name: 'Documented behaviour: input',
		match: "Sentences of Roblox's documentation about input that r-interface follows.",
		how: [DOCUMENTED],
		roblox: DOCS,
		groups: [
			['docs-input', 'GUI input, focus and selection'],
			['docs-touch', 'Touch'],
			['docs-gamepads', 'Gamepads and input actions'], ['docs-sensors', 'Motion sensors'],
			['docs-user_input', 'Input services and InputObject'],
			['docs-world_input', 'Tools, click detectors and proximity prompts'],
			['docs-detectors_and_prompts', 'Overlapping detectors and prompts'],
			['docs-input_actions', 'Input actions, contexts and bindings'],
			['docs-devices', 'Gamepad cursor and haptics'],
			['docs-input_service', 'Input service members'],
			['docs-cursor', 'Cursor and selection images'],
			['docs-keys', 'Window keys and gamepad buttons'],
			['docs-virtual_keys', 'CreateVirtualInput keys'],
			['docs-input_types', 'Input types, modifiers and mouse actions'],
			['docs-input_types_touch', 'Input types on touch devices'], ['docs-orientation', 'Phone orientation'],
			['docs-world_objects', 'Prompts, click and drag detectors, tools'],
			['docs-gui_pointer_input', 'Pointer input, TextBox focus, bindings'],
			['docs-touch_and_gui_input', 'Touches and gestures'],
		],
	},
	{
		id: 'play-docs',
		name: 'Documented behaviour: play',
		match: "Sentences of Roblox's documentation about players, characters, cameras and sound that r-interface follows.",
		how: [DOCUMENTED, `The cases with Roblox's own player scripts, and some with its sounds, ${OWN_PC}`],
		roblox: DOCS,
		groups: [
			['docs-play_defaults', 'Defaults and limits'],
			['docs-characters', 'Players and humanoids'],
			['docs-players', 'Players, starter containers and PlayerGui'],
			['docs-humanoid_camera', 'Humanoid, camera, teleport and VR members'],
			['docs-camera', 'Camera projection and fields of view'],
			['docs-modes', 'Camera and movement modes'],
			['docs-modes_touch', 'Camera and movement modes, touch'],
			['docs-sound', 'Sound playback'],
			['docs-audio', 'Audio API and sound groups'],
			['docs-teleport', 'Teleport options'],
			['docs-joining', 'Joining, spawning and leaving'],
			['docs-social', 'Friends, names, avatars and arrivals'],
		],
	},
	{
		id: 'gui-docs',
		name: 'Documented behaviour: GUI',
		match: "Sentences of Roblox's documentation about GUI that r-interface follows.",
		how: [DOCUMENTED, `The cases that measure or draw text in Roblox's own fonts ${OWN_PC}`],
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
			['docs-gui_draw_api', 'Corners, strokes and gradients'],
			['docs-gui_render_api', 'Frames, borders and images as drawn'],
			['docs-gui_effects_api', 'Strokes, gradients and shadows as drawn'],
			['docs-gui_containers_api', 'ScreenGui and other containers'],
			['docs-gui_styles_api', 'Style sheets and style rules'],
			['docs-drag', 'Dragging'],
			['docs-gui_drag_api', 'UIDragDetector properties'],
		],
	},
	{
		id: 'input-enums',
		name: 'Enums: input and play',
		match: "Enum items with the name, value and type Roblox's API reference gives them.",
		roblox: "Roblox's API reference",
		groups: [['docs-enums', 'Enum items']],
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

// A group recorded against a recording that names no allowed source: one case for the whole recording, not measured
function oldRecording(name, record, capture, taken) {
	const scenes = Array.isArray(taken.scenes) ? ` over ${taken.scenes.length.toLocaleString('en-US')} scenes` : '';
	return { name, total: 1, match: 0, failing: [], passing: [], notMeasured: [notMeasured({ name: `${record.total.toLocaleString('en-US')} results${scenes}`, path: capture }, 'old-source')] };
}

export function recordedCategories(records, { root = ROOT, categories = withMarkedGroups(CATEGORIES, markedGroups(root)), installed = null } = {}) {
	return categories.map((cat) => {
		const versions = new Set();
		let automation = 0, recorded = 0;
		const groups = cat.groups.map(([recordId, name, capture]) => {
			const file = join(records, `${recordId}.json`);
			if (!existsSync(file)) throw new Error(`collect: no ${file}: run the Rust tests with R_INTERFACE_PARITY_RECORDS set`);
			const record = withInstalled(readJson(file), recordId, installed);
			const group = { name, total: record.total, match: record.match, failing: record.failing, ...(record.passing ? { passing: record.passing } : {}), ...(record.notMeasured ? { notMeasured: record.notMeasured } : {}) };
			if (!capture) return group;
			const taken = readJson(join(root, capture));
			if (!ALLOWED_SOURCE.test(taken.source ?? '')) return oldRecording(name, record, capture, taken);
			recorded++;
			if (automated(taken.source)) automation++;
			const version = CLIENT.exec(taken.studio ?? '')?.[1];
			if (!version) throw new Error(`collect: ${capture} does not name the Roblox client it was captured in`);
			versions.add(version);
			return group;
		});
		const roblox = cat.roblox ?? (versions.size ? `Roblox ${[...versions].sort().join(' and ')}` : undefined);
		// (how it is measured: what the category says of itself, then how many of its recordings our own automation tool made)
		const how = [...(cat.how ?? []), ...(automation ? [automationNote(automation, recorded, 'groups of recorded results')] : [])];
		return { id: cat.id, name: cat.name, match: cat.match, ...(roblox ? { roblox } : {}), ...(how.length ? { how } : {}), groups };
	});
}

// A member's name as the coverage compares it: a method written with a dot (`TextBox.CaptureFocus`) is the same member,
// and an enum item may be named without its `Enum.` prefix (`UIFlexAlignment.Fill`)
export const memberKey = (name) => name.replace(':', '.').replace(/^Enum\./, '');

// Records of lookup-table checks (an enum item's Value, Name and EnumType): they score their own row but cover no member in
// an API coverage row, where an item counts only once a behaviour case names it
export const LOOKUP_RECORDS = new Set(['docs-enums']);

// Every documented case the Rust tests recorded (docs-*.json), by each member it names (its page and its covers): { page: [{ name,
// path, line, passed, note, reason? }] }, `reason` for one that isn't measured
export function documentedCases(records, installed = null) {
	const byPage = {};
	const files = existsSync(records) ? readdirSync(records).filter((x) => /^docs-[a-z0-9_-]+\.json$/.test(x) && !LOOKUP_RECORDS.has(x.slice(0, -5))).sort() : [];
	for (const f of files) {
		const raw = readJson(join(records, f));
		const record = withInstalled(raw, f.slice(0, -5), installed);
		// (a case that isn't measured keeps the members its CI record names)
		const away = (record.notMeasured ?? []).map((u) => ({ ...raw.failing.find((c) => c.name === u.name), note: undefined, ...u }));
		for (const [list, passed] of [[record.passing ?? [], true], [record.failing ?? [], false], [away, false]]) {
			for (const c of list) {
				for (const page of new Set([c.page, ...(c.covers ?? [])].filter(Boolean).map(memberKey))) (byPage[page] ??= []).push({ name: c.name, path: c.path, line: c.line, passed, note: c.note, ...(c.installed ? { installed: c.installed } : {}), ...(c.reason ? { reason: c.reason } : {}) });
			}
		}
	}
	return byPage;
}

// The members Play probes check (probe-cases.json's `covers`), each with how its probes went, as documentedCases gives the documented ones
export function coveringPlays(category, cases) {
	const byPage = {};
	for (const group of category?.groups ?? []) {
		for (const [list, passed] of [[group.passing, true], [group.failing, false], [group.notMeasured ?? [], false]]) {
			for (const c of list) {
				for (const member of cases[`${group.name}/${c.name}`]?.covers ?? []) (byPage[memberKey(member)] ??= []).push({ ...c, passed, ...(passed || c.reason ? {} : { note: c.note ?? `the play session "${c.name}" goes otherwise` }) });
			}
		}
	}
	return byPage;
}

// The categories of documented members: one per data/docs/scope-<area>.json, a case per documented member. A member listed by two
// groups (in one scope or two) stops the collect, so no member counts twice.
export function coverageCategories(records, { dir, installed = null, played = {} } = {}) {
	const cases = documentedCases(records, installed);
	const covering = new Set(Object.keys(played));
	const seen = new Map();
	const files = scopeFiles(dir);
	// The members no accepted recording can show, each with what stands in the way. One that has a case after all stops the collect.
	const apart = files.length ? join(dirname(files[0]), 'not-recordable.json') : '';
	const reasons = existsSync(apart) ? readJson(apart) : {};
	const unused = new Set(Object.keys(reasons));
	const categories = files.map((file) => {
		const scope = readJson(file);
		const membersFile = membersFileOf(file);
		if (!existsSync(membersFile)) throw new Error(`collect: no ${membersFile}: run tools/parity-page/members.mjs`);
		const members = readJson(membersFile);
		const rel = `data/docs/${basename(membersFile)}`;
		if (JSON.stringify(members.groups.map((g) => g.name)) !== JSON.stringify(scope.groups.map((g) => g.name))) {
			throw new Error(`collect: ${rel} does not have ${basename(file)}'s groups: run tools/parity-page/members.mjs`);
		}
		const groups = members.groups.map((g) => {
			const group = { name: g.name, total: g.members.length, match: 0, failing: [], passing: [], notMeasured: [] };
			for (const member of g.members) {
				const where = `${basename(file)} / ${g.name}`;
				if (seen.has(member)) throw new Error(`collect: ${member} is in ${seen.get(member)} and in ${where}: a member counts in one group only`);
				seen.set(member, where);
				covering.delete(memberKey(member));
				const found = [...(cases[memberKey(member)] ?? []), ...(played[memberKey(member)] ?? [])];
				// (one CI ran itself before one only a PC with Studio could)
				const pass = found.find((c) => c.passed && !c.installed) ?? found.find((c) => c.passed);
				const differs = found.find((c) => !c.passed && !c.reason);
				if (pass) {
					group.match++;
					group.passing.push({ name: member, path: pass.path, line: pass.line, ...(pass.installed ? { installed: pass.installed } : {}) });
				} else if (differs) group.failing.push({ name: member, ...(differs.note ? { note: differs.note } : {}), path: differs.path, line: differs.line });
				// (a member whose every documented case isn't measured isn't either, for the same reason)
				else if (found.length) group.notMeasured.push(notMeasured({ name: member, path: found[0].path, line: found[0].line }, found[0].reason, found[0].note));
				else if (unused.delete(member)) group.notMeasured.push(notMeasured({ name: member, path: rel }, 'not-recordable', reasons[member]));
				else group.notMeasured.push(notMeasured({ name: member, path: rel }, 'no-test'));
			}
			return group;
		});
		const { id, name, match, roblox } = scope.category;
		return { id, name, match, how: ['A member matches when a case of "Documented behaviour" or a recorded play session that checks it matches. A member that nothing checks yet is not measured.'], roblox: roblox ?? "Roblox's API reference", groups: groups.filter((g) => g.total > 0) };
	});
	if (unused.size) throw new Error(`collect: ${basename(apart)} lists ${[...unused].join(', ')}, which has a case or is no member`);
	if (covering.size) throw new Error(`collect: probe-cases.json covers ${[...covering].join(', ')}, which is no documented member`);
	return categories;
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

// A cause ({ engine, category, group, case? }) as a link into its site: { site, href, label, failing }, `failing` while it doesn't
// match, measured or not. A cause whose category, group or case the site doesn't have is a dead link and throws.
export function causeLink(cause, sites) {
	const dead = (what) => new Error(`collect: dead link in tools/play/causes.json: ${cause.engine} has no ${what} (${JSON.stringify(cause)})`);
	const data = sites[cause.engine];
	const cat = data?.categories?.find((c) => c.id === cause.category);
	if (!cat) throw dead(`category ${cause.category}`);
	const index = cat.groups.findIndex((g) => g.name === cause.group);
	if (index < 0) throw dead(`group ${cause.group} in ${cat.id}`);
	const group = cat.groups[index];
	const href = `${cat.id}/${slugs(cat.groups.map((g) => g.name))[index]}/`;
	const label = `${cause.engine} › ${cat.name} › ${group.title ?? group.name}`;
	if (cause.case === undefined) return { site: cause.engine, href, label, failing: group.match < group.total };
	const [at, anchor] = [...caseAnchors(group)].find(([c]) => c.name === cause.case) ?? [];
	if (!at) throw dead(`case ${cause.case} in ${cat.id} / ${group.name}`);
	return { site: cause.engine, href: `${href}#${anchor}`, label: `${label} › ${cause.case}`, failing: !(group.passing ?? []).includes(at) };
}

// What the tools write of a scene they have nothing to compare for, each as the page's reason and, where it helps a reader, an
// explanation. A text no line here knows stops the collect: add its line, with a reason from states.mjs.
const SCENE_REASONS = [
	[/^not recorded (in Studio )?yet$/, 'no-recording'],
	[/^Studio's repeats of this recording disagree/, 'recordings-disagree'],
	[/^its recording fails its checks: .*\bno network\b/, 'recording-incomplete', 'It was made without a network connection, so some of its fonts could not load.'],
	[/^its recording fails its checks: /, 'recording-incomplete'],
	[/^recorded without its pixels$/, 'recording-incomplete', 'It has no picture.'],
	[/^not checked: the recording doesn't say whether Studio drew its text/, 'recording-incomplete', "It doesn't say whether Roblox drew its text on whole pixels or between them."],
	[/^Studio drew this picture's text on \w+ pixels/, 'recording-unclear', 'Roblox drew the text on whole pixels in some sessions and between them in others, and r-interface draws it the other way than this recording.'],
	[/^this machine has no .+ font/, 'needs-font'],
	...[NOT_RUN.noFonts, NOT_RUN.openFonts, NOT_RUN.textures, NOT_RUN.capture, NOT_RUN.noPixels, NOT_RUN.drawing].map((text) => [{ test: (t) => t === text }, 'needs-roblox']),
];
// A text of the tools as { reason, note? }; null for one that says the scene was checked and differs
export function sceneReason(text) {
	if (/^(r-interface failed|not drawn)(:|$)/.test(text)) return null;
	const found = SCENE_REASONS.find(([known]) => known.test(text));
	if (!found) throw new Error(`collect: "${text}" is no reason the page knows: give it a line in SCENE_REASONS, with a reason from states.mjs`);
	return { reason: found[1], ...(found[2] ? { note: found[2] } : {}) };
}

// Counts a case this run could not check as our own PC, which has a Studio install, found it (`installed`, its group `id`, the
// case's `key` there) while that is current; else as not measured. Returns whether that PC measured it.
export function countFromOwnPc(group, { name, key = name, where = {}, installed, id }) {
	const answers = installed?.groups[id];
	const entry = answers?.cases[key];
	group.total++;
	const away = entry?.note && entry.result !== 'pass' && (entry.result !== 'fail' || /^not checked: /.test(entry.note)) ? sceneReason(entry.note) : null;
	if (away || !entry) {
		const { reason, note } = away ?? { reason: 'needs-roblox', note: installed?.stale?.some((s) => s.group === id) ? OUT_OF_DATE : undefined };
		(group.notMeasured ??= []).push(notMeasured({ name, ...where }, reason, note));
		return false;
	}
	const from = { studio: answers.studio, date: answers.date, commit: answers.commit };
	const n = entry.numbers;
	if (entry.result === 'pass') { group.match++; (group.passing ??= []).push({ name, ...where, installed: from }); }
	else if (n && Number.isInteger(n.match) && Number.isInteger(n.total) && n.match < n.total) group.failing.push({ name, match: n.match, total: n.total, unit: n.unit, ...where, installed: from });
	else group.failing.push({ name, ...(entry.note && entry.note !== 'differs' ? { note: entry.note } : {}), ...where, installed: from });
	return true;
}

// What r-interface play says of a case it can't play (scenarios.mjs NEEDS), for the page
const playNote = (note) => note.replace(/^not built: /, '');

// The Play category and its results: a group per scenario group, a case per scenario, a result per step
export function playCategory(records, sites, { scenarios = loadScenarios(), causes = loadCauses(scenarios), root = ROOT, installed = null } = {}) {
	const file = join(records, 'play.json');
	if (!existsSync(file)) throw new Error(`collect: no ${file}: run tools/play/run.mjs`);
	const { scenarios: played = {}, probes: ran = {} } = readJson(file);
	const versions = new Set();
	let automation = 0, recorded = 0, ownPc = 0;
	const results = {};
	const text = readFileSync(join(root, 'tools', 'play', 'scenarios.json'), 'utf8');
	const away = (group, name, key, where) => {
		group.total--;
		if (countFromOwnPc(group, { name, key, where, installed, id: PLAY_GROUP })) ownPc++;
	};
	const unmeasured = (group, name, where, reason, note) => (group.notMeasured ??= []).push(notMeasured({ name, ...where }, reason, note));
	// (every cause is checked, a failing step or not, so a dead one never waits for its step to fail)
	const links = new Map(Object.entries(causes).flatMap(([key, steps]) => Object.entries(steps).map(([label, list]) => [`${key}\n${label}`, list.map((c) => causeLink(c, sites))])));
	const groups = scenarios.groups.map((name) => ({ name, total: 0, match: 0, failing: [], passing: [] }));
	for (const s of scenarios.scenarios) {
		const group = groups.find((g) => g.name === s.group);
		const where = { path: 'tools/play/scenarios.json', line: scenarioLine(s, text) };
		const run = played[id(s)];
		if (!run) throw new Error(`collect: ${file} has no scenario ${id(s)}: run tools/play/run.mjs on every scenario`);
		// (r-interface's frame against r-object's: nothing of Roblox's is in it)
		if (s.needs === 'r-object') {
			(group.notApplicable ??= []).push(notApplicable({ name: s.name, ...where }, 'other-tool'));
			continue;
		}
		const capture = join(root, captureFile(s));
		if (!existsSync(capture)) throw new Error(`collect: no capture ${captureFile(s)}: the scenarios need a capture on a Roblox client (tools/play/README.md)`);
		const taken = readJson(capture);
		group.total++;
		if (!ALLOWED_SOURCE.test(taken.source ?? '')) { unmeasured(group, s.name, where, 'old-source'); continue; }
		recorded++;
		if (automated(taken.source)) automation++;
		if (run.note === PLAY_NEEDS.studio) { away(group, s.name, id(s), where); continue; }
		if (run.note) { group.failing.push({ name: s.name, note: playNote(run.note), ...where }); continue; }
		const version = CLIENT.exec(taken.studio ?? '')?.[1];
		if (!version) throw new Error(`collect: ${captureFile(s)} does not name the Roblox client it was captured in`);
		versions.add(version);
		const truth = taken.lines;
		if (!Array.isArray(truth) || truth.length !== s.steps.length || !s.steps.every((step, k) => typeof truth[k] === 'string' && truth[k].startsWith(`${step.label}: `))) {
			throw new Error(`collect: ${captureFile(s)} does not have scenario ${id(s)}'s steps: capture it again`);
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
		if ([...group.failing, ...group.passing, ...(group.notMeasured ?? [])].some((c) => c.name === p.name)) throw new Error(`collect: ${PROBES_FILE}:${p.line}: ${p.group} already has a case named ${p.name}`);
		group.total++;
		const where = { path: PROBES_FILE, line: p.line };
		const key = `${p.group}/${p.name}`;
		const entry = answers?.probes?.[key];
		// (takes that disagree settle nothing: all of them stay in the file, and none is picked to compare with)
		if (entry?.disagree) {
			if (entry.line !== undefined || entry.disagree.every((l) => sameLine(entry.disagree[0], l, cases[key]?.tol))) throw new Error(`collect: ${PROBES_CAPTURE}'s ${key} says its takes disagree, and they don't`);
			unmeasured(group, p.name, where, 'recordings-disagree');
			continue;
		}
		const truth = entry?.line;
		const left = cases[key]?.left;
		if (left && truth !== undefined) throw new Error(`collect: probe-cases.json says why nothing records ${key}, which has a recording`);
		if (truth === undefined) { unmeasured(group, p.name, where, left ? 'not-recordable' : 'no-recording', left); continue; }
		const run = ran[key];
		if (!run) throw new Error(`collect: ${file} has no probe ${key}: run tools/play/run.mjs on every recorded probe`);
		// (a probe may name a source of its own, as one our own automation tool recorded does; else the file's)
		const source = entry.source ?? answers.source;
		if (!ALLOWED_SOURCE.test(source ?? '')) { unmeasured(group, p.name, where, 'old-source'); continue; }
		recorded++;
		if (automated(source)) automation++;
		const build = STUDIO.exec(entry.studio ?? answers.studio ?? '')?.[1];
		if (!build) throw new Error(`collect: ${PROBES_CAPTURE}'s ${key} names no Roblox Studio build`);
		versions.add(build);
		if (run.note === PLAY_NEEDS.studio) { away(group, p.name, key, where); continue; }
		if (run.note) { group.failing.push({ name: p.name, note: playNote(run.note), ...where }); continue; }
		const ours = run.line ?? `error ${run.error}`;
		const same = sameLine(truth, ours, cases[key]?.tol);
		if (same) { group.match++; group.passing.push({ name: p.name, ...where }); }
		else group.failing.push({ name: p.name, match: 0, total: 1, unit: 'lines', ...where });
		((results[p.group] ??= {}))[p.name] = { lines: [truth], differ: same ? [] : [[0, ours]] };
	}
	const roblox = `Roblox${versions.size ? ` ${[...versions].sort().join(' and ')}` : ''}`;
	const how = [
		'Each case plays a small place, some with a scripted player, and reads what happens at each step. It matches when every step reads the same as in Roblox.',
		...(automation ? [automationNote(automation, recorded, 'recorded cases')] : []),
		...(ownPc ? [`The cases that run Roblox's own player scripts or measure the loudness of a built-in sound ${OWN_PC}`] : []),
	];
	return {
		category: { id: 'play', name: 'Play sessions', match: 'Play sessions that go the same in r-interface as in Roblox.', roblox, how, groups: groups.filter((g) => g.total > 0 || g.notApplicable) },
		results,
	};
}

// Older text recordings that r-interface's text tests (native/tests/text_studio.rs, text_hinted.rs) compare with, each with the
// scene that asks its question again. None names an allowed source, so each is one case that isn't measured, until its scene is
// published; from then on the question is counted once, as that scene in its area, and the older recording leaves this group.
export const OLDER_CAPTURES = [
	['data/studio/text-bounds-1.5x.json', 'Text bounds at 1.5x', 'ui-text/text-bounds-grid'],
	['data/studio/text-bounds-linegap-1.5x.json', 'Line gaps at 1.5x', 'ui-text/text-bounds-linegap'],
	['data/studio/text-bounds-linegap-1x.json', 'Line gaps at 1x', 'ui-text/text-bounds-linegap-1x'],
	['data/studio/wrap-1.5x.json', 'Wrapping and TextScaled at 1.5x', 'ui-text/text-wrap-scaled-lineheight'],
	['data/studio/sweep-1.5x.json', 'Font and size sweep at 1.5x', 'ui-text/text-size-device-sweep'],
	['data/studio/ellipsis.json', 'Truncation ellipsis', 'ui-text/text-truncate-ellipsis'],
	['data/studio/dotted-glyphs.json', 'Dotted glyphs', 'ui-text/text-dotted-glyphs'],
];
// The older recordings whose question no published scene asks yet, none measured
export function olderCaptures(published) {
	const asked = new Set(published.map(({ area, scene }) => `${area}/${scene}`));
	return OLDER_CAPTURES.filter(([, , scene]) => !asked.has(scene)).map(([path, name]) => notMeasured({ name, path }, 'old-source'));
}

// The interface scenes (tools/studio-recordings/README.md): a group per area, a case per scene's values and one per scene's picture,
// each scene's values as its results. Nothing counts as a match without Studio's recorded value. A case this run could not check (no
// Studio fonts, no Studio picture in this copy) is counted as our own PC found it (data/parity/installed.json, group studio-<area>)
// while that is current, marked with it; else it isn't measured.
const STUDIO_AREAS = { 'ui-layout': 'Layout', 'ui-text': 'Text', 'ui-richtext': 'Rich text', 'ui-draw': 'Drawing', 'ui-image': 'Images', 'ui-style': 'Styles', 'ui-world': 'World GUIs' };
export function studioCategory(records, { published = loadPublished(), installed = null } = {}) {
	const file = join(records, 'studio-recordings.json');
	if (!existsSync(file)) throw new Error(`collect: no ${file}: run tools/studio-recordings/run.mjs`);
	const ran = readJson(file).scenes ?? {};
	const versions = new Set();
	let recorded = 0, automation = 0, ownPc = 0;
	const groups = new Map();
	const results = {};
	const show = (key, value) => `${key}: ${JSON.stringify(value)}`;
	for (const { area, scene, file: path, data } of published) {
		const name = STUDIO_AREAS[area] ?? area;
		if (!groups.has(name)) groups.set(name, { name, total: 0, match: 0, failing: [], passing: [] });
		const group = groups.get(name);
		const run = ran[`${area}/${scene}`];
		if (!run) throw new Error(`collect: ${file} has no scene ${area}/${scene}: run tools/studio-recordings/run.mjs on every scene`);
		const score = (caseName, outcome, lines) => {
			if (outcome.notRun) {
				if (countFromOwnPc(group, { name: caseName, where: { path }, installed, id: `studio-${area}` })) ownPc++;
				return;
			}
			group.total++;
			const text = outcome.refused ?? outcome.note;
			const away = text ? sceneReason(text) : null;
			if (away) (group.notMeasured ??= []).push(notMeasured({ name: caseName, path }, away.reason, away.note));
			else if (text) group.failing.push({ name: caseName, note: text, path });
			else if (outcome.match < outcome.total) group.failing.push({ name: caseName, match: outcome.match, total: outcome.total, unit: outcome.unit, path });
			else { group.match++; group.passing.push({ name: caseName, path }); }
			if (lines) ((results[name] ??= {}))[caseName] = lines;
		};
		if (!data.recorded) {
			score(scene, { note: data.why });
			if (data.wants_pixels) score(`${scene} (pixels)`, { note: data.why });
			continue;
		}
		versions.add(/\d+\.\d+/.exec(data.recorded.studio)?.[0] ?? data.recorded.studio);
		recorded++;
		// (our own automation tool's recordings say so: recorded.source "studio-automation <folder>")
		if (automated(data.recorded.source)) automation++;
		if (!run.values || (data.pixels && !run.pixels)) throw new Error(`collect: ${file} has nothing for ${area}/${scene}: run tools/studio-recordings/run.mjs on it`);
		const { values } = run;
		const pixels = run.pixels ?? { note: 'recorded without its pixels' };
		const uncompared = (o) => Boolean(o.note || o.notRun || o.refused);
		const lines = uncompared(values) ? null : { lines: data.rows.map(([key, value]) => show(key, value)), differ: values.differ.map(([i, ours]) => [i, ours === null ? null : show(data.rows[i][0], ours)]) };
		score(scene, uncompared(values) ? values : { ...values, unit: 'values' }, lines);
		if (data.pixels || data.wants_pixels) score(`${scene} (pixels)`, uncompared(pixels) ? pixels : { ...pixels, unit: 'pixels' });
	}
	const waiting = olderCaptures(published);
	const older = { name: 'Older text captures', title: 'Older text recordings', total: waiting.length, match: 0, failing: [], notMeasured: waiting };
	return {
		category: {
			id: 'studio',
			name: 'Interface scenes',
			match: 'Interfaces r-interface lays out and draws the same as Roblox.',
			roblox: `Roblox${versions.size ? ` ${[...versions].sort().join(' and ')}` : ''}`,
			how: [
				'Each scene is a script that builds an interface and reads positions, sizes, text and other properties back. The same script runs in Roblox Studio and in r-interface.',
				"A scene matches when every value it reads equals Roblox's, at the precision Roblox stores it. Its picture is a case of its own and matches when no pixel is more than 2 of 255 away from Roblox's.",
				...(automation ? [automationNote(automation, recorded, 'recorded scenes')] : []),
				'Roblox Studio drew text on whole pixels in some sessions and between them in others. A picture with text is compared only when Roblox drew it the way r-interface does.',
				...(ownPc ? [`Some pictures need Roblox's fonts or built-in textures. Others aren't published with the repository. We check those on our own PC, which has Roblox Studio.`] : []),
			],
			groups: [...groups.values(), ...(older.total ? [older] : [])],
		},
		results,
	};
}

export async function collect(records, { repo, commit, measured = new Date().toISOString(), siblings } = {}) {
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
	if (!siblings && Object.keys(causes).length) throw new Error('collect: --siblings (or GITHUB_REPOSITORY_OWNER in CI) is needed to check tools/play/causes.json');
	const sites = { ...(siblings ? await siblingSites(siblings) : {}), "r-interface": { categories } };
	const play = playCategory(records, sites, { scenarios, causes, installed });
	categories.push(play.category);
	const studio = studioCategory(records, { installed });
	categories.push(studio.category);
	const probeCases = readJson(join(ROOT, 'tools', 'play', 'probe-cases.json'));
	categories.push(...coverageCategories(records, { installed, played: coveringPlays(play.category, probeCases) }));
	const data = { schema: SCHEMA, engine: 'r-interface', repo, commit, version, measured, categories };
	// (the results file goes with this commit's data alone: build.mjs refuses any other)
	return { data, results: { schema: SCHEMA, engine: 'r-interface', commit, categories: { play: play.results, studio: studio.results } } };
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
