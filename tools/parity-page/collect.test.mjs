// node --test tools/parity-page/collect.test.mjs: r-interface's collect.mjs, its Play category (tools/play/README.md) and the
// links from a failing step to the cases elsewhere that cause it (tools/play/causes.json): a link to a case its site
// doesn't have stops the collect.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { captureFile, checkCauses, checkScenarios, id, loadCauses, loadScenarios, probeNames, ROOT, rInterfaceEvent, sameLine } from '../play/scenarios.mjs';
import { playProbe, playsOffline, recordedDeltas, videoArgs } from '../play/run.mjs';
import { PROBES_FILE, loadProbes, probeId, studioProbes } from '../play/probe-cases.mjs';
import { ALLOWED_SOURCE, CATEGORIES, causeLink, coverageCategories, docsMarker, markedGroups, memberKey, coveringPlays, playCategory, recordedCategories, sceneReason, withMarkedGroups } from './collect.mjs';
import { PLAY_GROUP, playCases, playStudioIds } from './check-installed.mjs';
import { enumCases, membersFileOf, parseReference, scopeFiles } from './members.mjs';
import { OUT_OF_DATE } from './installed.mjs';
import { renderSite, validate, validateResults } from './render.mjs';
import { NOT_MEASURED } from './states.mjs';
import { NOT_RUN, loadPublished } from '../studio-recordings/run.mjs';

// What r-engine's site publishes, cut down: a probe group and a physics group
const rEngine = () => ({
	categories: [
		{ id: 'scripts', name: 'Script API', groups: [{ name: 'Client', total: 3, match: 1, failing: [{ name: 'humanoid_move' }, { name: 'tween_args' }], passing: [{ name: 'lists' }] }] },
		{ id: 'physics', name: 'Physics', groups: [{ name: 'a b', total: 1, match: 1, failing: [], passing: [{ name: 'x' }] }, { name: 'a-b', total: 2, match: 0, failing: [{ name: 'client/walk' }, { name: 'client walk' }] }] },
	],
});
const sites = () => ({ "r-engine": rEngine(), "r-object": { categories: [] }, "r-interface": { categories: [] } });

test('a cause is a link to its case\'s row on its group\'s page, on its own site', () => {
	assert.deepEqual(causeLink({ engine: 'r-engine', category: 'scripts', group: 'Client', case: 'humanoid_move' }, sites()),
		{ site: 'r-engine', href: 'scripts/client/#humanoid_move', label: 'r-engine › Script API › Client › humanoid_move', failing: true });
	// (the group's and the case's folder names are the page's own: unique among their siblings)
	assert.deepEqual(causeLink({ engine: 'r-engine', category: 'physics', group: 'a-b', case: 'client walk' }, sites()),
		{ site: 'r-engine', href: 'physics/a-b-2/#client-walk-2', label: 'r-engine › Physics › a-b › client walk', failing: true });
	assert.equal(causeLink({ engine: 'r-engine', category: 'scripts', group: 'Client', case: 'lists' }, sites()).failing, false);
	assert.deepEqual(causeLink({ engine: 'r-engine', category: 'physics', group: 'a b' }, sites()), { site: 'r-engine', href: 'physics/a-b/', label: 'r-engine › Physics › a b', failing: false });
});

test("a cause is found in each state its case may be in, and shows its group's title", () => {
	const all = sites();
	all['r-engine'].categories[1].groups[1] = { name: 'a-b', title: 'Walking', total: 3, match: 1, failing: [{ name: 'run' }], passing: [{ name: 'walk' }], notMeasured: [{ name: 'swim', reason: 'no-recording' }] };
	const link = (name) => causeLink({ engine: 'r-engine', category: 'physics', group: 'a-b', case: name }, all);
	assert.deepEqual(link('swim'), { site: 'r-engine', href: 'physics/a-b-2/#swim', label: 'r-engine › Physics › Walking › swim', failing: true });
	assert.deepEqual([link('run').failing, link('walk').failing], [true, false]);
});

test('a cause its site doesn\'t have is a dead link', () => {
	for (const [cause, what] of [
		[{ engine: 'r-engine', category: 'scripts', group: 'Client', case: 'gone' }, /dead link .* r-engine has no case gone in scripts \/ Client/],
		[{ engine: 'r-engine', category: 'scripts', group: 'Server', case: 'x' }, /r-engine has no group Server in scripts/],
		[{ engine: 'r-engine', category: 'networking', group: 'x' }, /r-engine has no category networking/],
		[{ engine: 'r-object', category: 'rendering', group: 'x' }, /r-object has no category rendering/],
	]) assert.throws(() => causeLink(cause, sites()), what);
});

// A scenario kit in a folder of its own: two scenarios of one group, their captures, and what r-interface play read
function kit({ played, causes = {} }) {
	const root = mkdtempSync(join(tmpdir(), 'r-interface-play-collect-'));
	const scenarios = {
		groups: ['Boot', 'Input'],
		scenarios: [
			{ group: 'Boot', name: 'joins', frames: 10, events: [], steps: [{ f: 0, probe: 'character', label: 'spawns' }, { f: 5, probe: 'root', tol: 0.1, label: 'stands' }] },
			{ group: 'Boot', name: 'walks', frames: 10, events: [{ f: 1, key: 'W', down: true }], steps: [{ f: 0, probe: 'humanoid', label: 'walks' }, { f: 2, probe: 'root', label: 'moves' }] },
			{ group: 'Input', name: 'studio', needs: 'studio', frames: 1, events: [], steps: [{ f: 0, probe: 'input', label: 'x' }] },
		],
	};
	mkdirSync(join(root, 'tools', 'play'), { recursive: true });
	writeFileSync(join(root, 'tools', 'play', 'scenarios.json'), JSON.stringify(scenarios, null, '\t'));
	const capture = (s, lines, source = 'studio-public-api data/studio/play/x.json') => {
		mkdirSync(join(root, captureFile(s), '..'), { recursive: true });
		writeFileSync(join(root, captureFile(s)), JSON.stringify({ studio: 'Roblox 0.747.0.7471481 client', ...(source ? { source } : {}), lines }));
	};
	capture(scenarios.scenarios[0], ['spawns: R15, a root', 'stands: root at 0.00 3.00 0.00']);
	capture(scenarios.scenarios[1], ['walks: Running', 'moves: root at 0.00 3.00 -1.00']);
	capture(scenarios.scenarios[2], ['x: a touch device']);
	const records = join(root, 'records');
	mkdirSync(records);
	writeFileSync(join(records, 'play.json'), JSON.stringify({ schema: 1, scenarios: played }));
	return { root, records, scenarios, causes, capture };
}

test('Play: a scenario is a case, its steps its results, compared within each step\'s tolerance', () => {
	const { root, records, scenarios, causes } = kit({
		played: {
			'Boot/joins': { lines: ['spawns: R15, a root', 'stands: root at 0.05 3.00 0.00'] },
			'Boot/walks': { lines: ['walks: Running', 'moves: root at 0.00 3.00 0.00'] },
			'Input/studio': { note: 'needs Studio' },
		},
		causes: { 'Boot/walks': { moves: [{ engine: 'r-engine', category: 'scripts', group: 'Client', case: 'humanoid_move' }, { engine: 'r-engine', category: 'scripts', group: 'Client', case: 'lists' }], walks: [{ engine: 'r-engine', category: 'scripts', group: 'Client', case: 'tween_args' }] } },
	});
	try {
		const { category, results } = playCategory(records, sites(), { scenarios, causes, root });
		assert.equal(category.id, 'play');
		assert.equal(category.roblox, 'Roblox 0.747');
		assert.deepEqual(category.groups.map((g) => [g.name, g.match, g.total]), [['Boot', 1, 2], ['Input', 0, 1]]);
		assert.deepEqual(category.groups[0].passing, [{ name: 'joins', path: 'tools/play/scenarios.json', line: 8 }]);
		assert.deepEqual(category.groups[0].failing, [{ name: 'walks', match: 1, total: 2, unit: 'steps', path: 'tools/play/scenarios.json', line: 27 }]);
		// (a scenario that needs Studio's player scripts isn't measured here: in the total, and not as a match)
		assert.deepEqual(category.groups[1].failing, []);
		assert.deepEqual(category.groups[1].notMeasured, [{ name: 'studio', reason: 'needs-roblox', path: 'tools/play/scenarios.json', line: 51 }]);
		// (the step that differs names its failing cause, not the one that now matches; the step that matches names none)
		assert.deepEqual(results.Boot.walks, {
			lines: ['walks: Running', 'moves: root at 0.00 3.00 -1.00'],
			differ: [[1, 'moves: root at 0.00 3.00 0.00', [{ site: 'r-engine', href: 'scripts/client/#humanoid_move', label: 'r-engine › Script API › Client › humanoid_move' }]]],
		});
		assert.deepEqual(results.Boot.joins.differ, []);
		// (the page takes it: the data and the results validate, and the step's row links to r-engine's page)
		const data = { schema: 2, engine: 'r-interface', repo: 'o/r', commit: 'c', measured: '2026-12-04T00:00:00Z', categories: [category] };
		const all = { schema: 2, engine: 'r-interface', commit: 'c', categories: { play: results } };
		assert.deepEqual(validate(data), []);
		assert.deepEqual(validateResults(data, all), []);
		const page = renderSite(data, all).find((p) => p.dir === 'play/boot/walks/').html;
		assert.match(page, /<tr class="cause"><td colspan="2">Cause: <a href="..\/..\/..\/..\/r-engine\/scripts\/client\/#humanoid_move">r-engine › Script API › Client › humanoid_move<\/a><\/td><\/tr>/);
	} finally {
		rmSync(root, { recursive: true, force: true });
	}
});

test("Play: a case that needs Roblox's player scripts counts as our own PC found it while its record is current", () => {
	const played = { 'Boot/joins': { lines: ['spawns: R15, a root', 'stands: root at 0.00 3.00 0.00'] }, 'Boot/walks': { lines: ['walks: Running', 'moves: root at 0.00 3.00 -1.00'] }, 'Input/studio': { note: 'needs Studio' } };
	const k = kit({ played });
	const run = { studio: '0.751.0.1', date: '2026-12-19', commit: 'c'.repeat(40) };
	const where = { path: 'tools/play/scenarios.json', line: 51 };
	const input = (installed) => playCategory(k.records, sites(), { ...k, causes: {}, installed }).category;
	try {
		const recorded = (entry) => ({ groups: { [PLAY_GROUP]: { ...run, cases: { 'Input/studio': entry } } }, stale: [] });
		const passed = input(recorded({ result: 'pass' }));
		const group = passed.groups.find((g) => g.name === 'Input');
		assert.deepEqual([group.match, group.total, group.passing, group.notMeasured], [1, 1, [{ name: 'studio', ...where, installed: run }], undefined]);
		assert.match(passed.how.join(' '), /player scripts or measure the loudness of a built-in sound need files from a Roblox Studio install/);
		assert.deepEqual(validate({ schema: 2, engine: 'r-interface', repo: 'o/r', commit: 'c', measured: '2026-12-19T00:00:00Z', categories: [passed] }), []);
		const failed = input(recorded({ result: 'fail', numbers: { match: 1, total: 3, unit: 'steps' } })).groups.find((g) => g.name === 'Input');
		assert.deepEqual([failed.match, failed.total, failed.failing], [0, 1, [{ name: 'studio', match: 1, total: 3, unit: 'steps', ...where, installed: run }]]);
		// (one that failed with a text shows the text as it is)
		assert.equal(input(recorded({ result: 'fail', note: 'it stands still' })).groups.find((g) => g.name === 'Input').failing[0].note, 'it stands still');
		// (out of date, it isn't measured, and says why)
		const stale = input({ groups: {}, stale: [{ group: PLAY_GROUP, cases: ['Input/studio'], why: 'tools/play/run.mjs changed' }] }).groups.find((g) => g.name === 'Input');
		assert.deepEqual([stale.match, stale.total, stale.notMeasured], [0, 1, [{ name: 'studio', reason: 'needs-roblox', note: OUT_OF_DATE, ...where }]]);
	} finally {
		rmSync(k.root, { recursive: true, force: true });
	}
});

test('Play: measuring built-in sound samples needs Studio, timing the playback does not', async () => {
	const probes = loadProbes();
	const speaker = probes.find((p) => p.setup === 'speaker');
	assert.equal(speaker.place, 'playground');
	const soundIds = playStudioIds({ scenarios: [] }, probes.filter((p) => p.sound));
	assert.deepEqual(soundIds, [probeId(speaker)]);
	assert.deepEqual(await playProbe(speaker, {}, ''), { note: 'needs Studio' });
});

test("Play: the run on our own PC keeps each such case's result and step counts, and none for a case with no accepted recording", () => {
	const category = { groups: [
		{ name: 'Camera', passing: [{ name: 'a' }, { name: 'other' }], failing: [{ name: 'b', match: 2, total: 5, unit: 'steps' }, { name: 'd', note: 'not played in this run' }], notMeasured: [{ name: 'c', reason: 'old-source' }] },
		{ name: 'Boot', passing: [], failing: [], notMeasured: [{ name: 'q', reason: 'no-recording' }] },
	] };
	const ids = ['Camera/a', 'Camera/b', 'Camera/c', 'Boot/q'];
	assert.deepEqual(playCases(category, ids), { 'Camera/a': { result: 'pass' }, 'Camera/b': { result: 'fail', numbers: { match: 2, total: 5, unit: 'steps' } } });
	// (the scenarios and probes it plays are the ones that need Roblox's player scripts)
	const scenarios = { scenarios: [{ group: 'Camera', name: 'a', needs: 'studio' }, { group: 'Camera', name: 'z' }, { group: 'Boot', name: 'r', needs: 'r-object' }] };
	assert.deepEqual(playStudioIds(scenarios, [{ group: 'Boot', name: 'p', place: 'roblox-scripts' }, { group: 'Boot', name: 'o', place: 'playground' }]), ['Camera/a', 'Boot/p']);
});

test('Play: a dead cause stops the collect even while its step matches, and so does a missing run or capture', () => {
	const played = { 'Boot/joins': { lines: ['spawns: R15, a root', 'stands: root at 0.00 3.00 0.00'] }, 'Boot/walks': { error: 'r-interface play is not built' }, 'Input/studio': { note: 'needs Studio' } };
	const dead = kit({ played, causes: { 'Boot/joins': { spawns: [{ engine: 'r-engine', category: 'scripts', group: 'Client', case: 'renamed' }] } } });
	try {
		assert.throws(() => playCategory(dead.records, sites(), dead), /dead link in tools\/play\/causes\.json: r-engine has no case renamed/);
		// (r-interface play missing: the first step says so, the others were never read, and none blames a cause)
		const live = { 'Boot/walks': { walks: [{ engine: 'r-engine', category: 'scripts', group: 'Client', case: 'humanoid_move' }], moves: [{ engine: 'r-engine', category: 'scripts', group: 'Client', case: 'humanoid_move' }] } };
		const { results } = playCategory(dead.records, sites(), { ...dead, causes: live });
		assert.deepEqual(results.Boot.walks.differ, [[0, 'walks: r-interface play is not built'], [1, null]]);
		// (a step read names its cause; one where r-interface play stopped on an error doesn't)
		writeFileSync(join(dead.records, 'play.json'), JSON.stringify({ schema: 1, scenarios: { ...played, 'Boot/walks': { lines: ['walks: Sitting', 'moves: error r-interface play exited (1)'] } } }));
		const cause = { site: 'r-engine', href: 'scripts/client/#humanoid_move', label: 'r-engine › Script API › Client › humanoid_move' };
		assert.deepEqual(playCategory(dead.records, sites(), { ...dead, causes: live }).results.Boot.walks.differ, [[0, 'walks: Sitting', [cause]], [1, 'moves: error r-interface play exited (1)']]);
		writeFileSync(join(dead.records, 'play.json'), JSON.stringify({ schema: 1, scenarios: { 'Boot/joins': played['Boot/joins'] } }));
		assert.throws(() => playCategory(dead.records, sites(), { ...dead, causes: {} }), /has no scenario Boot\/walks/);
		writeFileSync(join(dead.records, 'play.json'), JSON.stringify({ schema: 1, scenarios: played }));
		rmSync(join(dead.root, captureFile(dead.scenarios.scenarios[1])));
		assert.throws(() => playCategory(dead.records, sites(), { ...dead, causes: {} }), /no capture data.studio.play.boot.walks\.json/);
	} finally {
		rmSync(dead.root, { recursive: true, force: true });
	}
});

test('causes.json names only scenarios and steps that exist, with well-formed causes', () => {
	const file = loadScenarios();
	assert.deepEqual(checkCauses(loadCauses(file), file), []);
	assert.match(checkCauses({ 'Boot/nope': { x: [{ engine: 'r-engine', category: 'a', group: 'b' }] } }, file).join('\n'), /no scenario Boot\/nope/);
	assert.match(checkCauses({ 'Boot/joins': { nope: [{ engine: 'r-engine', category: 'a', group: 'b' }] } }, file).join('\n'), /has no step "nope"/);
	assert.match(checkCauses({ 'Boot/joins': { 'the place loads': [{ engine: 'xyz', category: 'a', group: 'b' }] } }, file).join('\n'), /bad cause/);
});

test('the scenarios are well formed, each probe exists, and each scenario has a capture of its steps', () => {
	const file = loadScenarios();
	const probes = probeNames();
	assert.ok(probes.has('ready') && probes.has('log') && probes.has('act'));
	for (const s of file.scenarios) {
		if (s.needs === 'r-object') continue;
		const path = join(ROOT, captureFile(s));
		assert.ok(existsSync(path), `no capture for ${id(s)}: ${captureFile(s)}`);
		const capture = JSON.parse(readFileSync(path, 'utf8'));
		// (an older capture is a 0.747 client's; one from an allowed source names the build that recorded it)
		assert.match(capture.studio, ALLOWED_SOURCE.test(capture.source ?? '') ? /^Roblox \d+\.\d+\.\S+ client$/ : /^Roblox 0\.747\.\S+ client$/, captureFile(s));
		// (a capture from an allowed source must have the scenario's steps; an older one is not measured whatever it holds,
		// and a scenario may move on from it, as the ones whose keys became documented calls did)
		if (ALLOWED_SOURCE.test(capture.source ?? '')) assert.deepEqual(capture.lines.map((line, k) => line.startsWith(`${s.steps[k].label}: `)), s.steps.map(() => true), captureFile(s));
		// (a capture names no player: the scenarios' probes never read one)
		assert.doesNotMatch(capture.lines.join('\n'), /Player1|UserId|@/, captureFile(s));
	}
	const bad = structuredClone(file);
	bad.scenarios[0].steps[0].probe = 'nope';
	bad.scenarios[1].events.push({ f: 1, key: 'Q', down: true, wheel: 1 });
	bad.scenarios[2].group = 'Elsewhere';
	bad.scenarios[3].inputs = { keyboard: 'yes' };
	const problems = checkScenarios(bad, probes).join('\n');
	assert.match(problems, /has no probe nope/);
	assert.match(problems, /bad event/);
	assert.match(problems, /no group Elsewhere/);
	assert.match(problems, /bad inputs/);
});

test('a step matches within its tolerance, word for word', () => {
	assert.ok(sameLine('root at 0.00 3.00 -7.94', 'root at 0.20 3.00 -8.10', 0.3));
	assert.ok(!sameLine('root at 0.00 3.00 -7.94', 'root at 0.40 3.00 -8.10', 0.3));
	assert.ok(!sameLine('Running, moving 0.00', 'Freefall, moving 0.00', 1));
	assert.ok(!sameLine('a 1', 'a 1 2', 5));
	assert.ok(!sameLine('a 1', null));
	assert.ok(sameLine('x', 'x'));
});

test('events go to r-interface play in its session\'s shapes', () => {
	assert.deepEqual(rInterfaceEvent({ f: 1, mouse: 'down', button: 2, x: 3, y: 4 }), { type: 'down', button: 2, x: 3, y: 4 });
	assert.deepEqual(rInterfaceEvent({ f: 1, wheel: -1, x: 3, y: 4 }), { type: 'wheel', x: 3, y: 4, notches: -1 });
	assert.deepEqual(rInterfaceEvent({ f: 1, touch: 1, state: 'change', x: 3, y: 4 }), { type: 'move', x: 3, y: 4, finger: 1 });
	assert.deepEqual(rInterfaceEvent({ f: 1, pad: 'connect' }), { type: 'gamepad', connected: true });
	assert.deepEqual(rInterfaceEvent({ f: 1, button: 'ButtonX', down: true }), { type: 'key', key: 'ButtonX', down: true });
	assert.deepEqual(rInterfaceEvent({ f: 1, stick: 1, x: 0, y: 1 }), { type: 'stick', stick: 1, x: 0, y: 1 });
	assert.equal(rInterfaceEvent({ f: 1, act: 'respawn' }), null);
});

test('a frame step\'s r-object video has the network its session had, so both draw the same assets', () => {
	const frame = loadScenarios().scenarios.find((s) => s.needs === 'r-object');
	assert.ok(frame, 'a scenario compares with r-object video');
	const args = (opts) => videoArgs('rec', [1, 2], '1280x720', 'video', playsOffline(frame, opts));
	// (offline, a cold asset cache would give r-object video the meshes the live world never loaded)
	assert.ok(args({}).includes('--offline'));
	assert.ok(!args({ online: true }).includes('--offline'));
	assert.ok(!playsOffline({ needs: 'studio' }, {}));
	assert.deepEqual(args({}).slice(-2), ['--out', 'video']);
	assert.equal(args({})[args({}).indexOf('--times') + 1], '1,2');
});

test('a scenario whose capture names its frame deltas steps them; one that names none or bad ones steps 1/60 s', () => {
	const root = mkdtempSync(join(tmpdir(), 'deltas-'));
	try {
		const s = loadScenarios().scenarios.find((x) => x.needs === undefined && x.left === undefined);
		const file = join(root, captureFile(s));
		mkdirSync(join(file, '..'), { recursive: true });
		const write = (extra) => writeFileSync(file, JSON.stringify({ source: 'studio-public-api x', lines: [], ...extra }));
		assert.equal(recordedDeltas(s, root), null, 'no capture');
		write({});
		assert.equal(recordedDeltas(s, root), null, 'none named');
		write({ frame_deltas: [0.0042, 0.0051] });
		assert.deepEqual(recordedDeltas(s, root), [0.0042, 0.0051]);
		// (a delta that is no time a frame could take is not stepped)
		for (const bad of [[], [0], [-0.01], [2], ['0.004']]) {
			write({ frame_deltas: bad });
			assert.equal(recordedDeltas(s, root), null, JSON.stringify(bad));
		}
	} finally {
		rmSync(root, { recursive: true, force: true });
	}
});

test('the CLI writes the data and the results apart', () => {
	const { root, records } = kit({ played: {} });
	try {
		const collect = fileURLToPath(new URL('./collect.mjs', import.meta.url));
		const run = spawnSync(process.execPath, [collect, '--records', records, '--out', join(root, 'parity.json'), '--repo', 'o/r', '--commit', 'c'], { encoding: 'utf8' });
		// (the fixture's records lack the Rust tests' groups: the CLI refuses rather than writing a partial page)
		assert.notEqual(run.status, 0);
		assert.match(run.stderr, /no .*navigation-buttons\.json: run the Rust tests/);
		assert.ok(!existsSync(join(root, 'parity.json')));
	} finally {
		rmSync(root, { recursive: true, force: true });
	}
});

test('Play: a capture from an allowed source must name the build that recorded it, or the collect stops', () => {
	const played = { 'Boot/joins': { lines: ['spawns: R15, a root', 'stands: root at 0.00 3.00 0.00'] }, 'Boot/walks': { lines: [] }, 'Input/studio': { note: 'needs Studio' } };
	const k = kit({ played });
	try {
		const joins = join(k.root, captureFile(k.scenarios.scenarios[0]));
		const lines = ['spawns: R15, a root', 'stands: root at 0.00 3.00 0.00'];
		const source = 'studio-public-api parity/play_boot_joins/x';
		for (const studio of [undefined, '', 'Roblox Studio', 'a client']) {
			writeFileSync(joins, JSON.stringify({ ...(studio === undefined ? {} : { studio }), source, lines }));
			assert.throws(() => playCategory(k.records, sites(), { ...k, causes: {} }), /does not name the Roblox client/, JSON.stringify(studio));
		}
		writeFileSync(joins, JSON.stringify({ studio: 'Roblox 0.751.630.7511057 client', source, lines }));
		const { category } = playCategory(k.records, sites(), { ...k, causes: {} });
		// (the kit's other captures name 0.747)
		assert.equal(category.roblox, 'Roblox 0.747 and 0.751');
	} finally {
		rmSync(k.root, { recursive: true, force: true });
	}
});

test('Play: a capture that names no allowed source is not measured, however well r-interface agrees with it', () => {
	const played = {
		'Boot/joins': { lines: ['spawns: R15, a root', 'stands: root at 0.00 3.00 0.00'] },
		'Boot/walks': { lines: ['walks: Running', 'moves: root at 0.00 3.00 -1.00'] },
		'Input/studio': { note: 'needs Studio' },
	};
	const k = kit({ played });
	try {
		k.capture(k.scenarios.scenarios[0], ['spawns: R15, a root', 'stands: root at 0.00 3.00 0.00'], null);
		k.capture(k.scenarios.scenarios[2], ['x: a touch device'], null);
		const { category, results } = playCategory(k.records, sites(), { ...k, causes: {} });
		assert.deepEqual(category.groups.map((g) => [g.name, g.match, g.total]), [['Boot', 1, 2], ['Input', 0, 1]]);
		assert.deepEqual([category.groups[0].failing, category.groups[0].notMeasured], [[], [{ name: 'joins', reason: 'old-source', path: 'tools/play/scenarios.json', line: 8 }]]);
		// (the source decides before r-interface play's own note does)
		assert.equal(category.groups[1].notMeasured[0].reason, 'old-source');
		assert.equal(results.Boot.joins, undefined);
		assert.deepEqual(results.Boot.walks.differ, []);
	} finally {
		rmSync(k.root, { recursive: true, force: true });
	}
});

test('Play: a scenario compared with r-object rather than Roblox doesn\'t apply, outside the total', () => {
	const k = kit({ played: { 'Boot/joins': { lines: [] }, 'Boot/walks': { lines: [] }, 'Input/studio': { note: 'x' }, 'Frame/live': { lines: ['a: same frame'] } } });
	try {
		const scenarios = structuredClone(k.scenarios);
		scenarios.groups.push('Frame');
		scenarios.scenarios.push({ group: 'Frame', name: 'live', needs: 'r-object', frames: 1, events: [], steps: [{ f: 0, label: 'a' }] });
		writeFileSync(join(k.root, 'tools', 'play', 'scenarios.json'), JSON.stringify(scenarios, null, '\t'));
		const frame = playCategory(k.records, sites(), { ...k, scenarios, causes: {} }).category.groups.find((g) => g.name === 'Frame');
		assert.deepEqual([frame.total, frame.match, frame.failing, frame.passing], [0, 0, [], []]);
		assert.deepEqual(frame.notApplicable.map((c) => [c.name, c.reason]), [['live', 'other-tool']]);
	} finally {
		rmSync(k.root, { recursive: true, force: true });
	}
});

test('a recorded group whose capture names no allowed source is one case, not measured; a documented group lists every case', () => {
	const root = mkdtempSync(join(tmpdir(), 'r-interface-collect-groups-'));
	try {
		const records = join(root, 'records');
		mkdirSync(records);
		mkdirSync(join(root, 'data'));
		writeFileSync(join(root, 'data', 'old.json'), JSON.stringify({ studio: 'Roblox 0.747.0.1 client', scenes: [1, 2, 3] }));
		writeFileSync(join(root, 'data', 'new.json'), JSON.stringify({ studio: 'Roblox 0.750.0.1 client', source: 'studio-public-api data/new.json' }));
		writeFileSync(join(records, 'old.json'), JSON.stringify({ total: 7201, match: 7201, failing: [] }));
		writeFileSync(join(records, 'new.json'), JSON.stringify({ total: 2, match: 1, failing: [{ name: 'b' }] }));
		const passing = [{ name: 'GuiService.SelectedObject: x', page: 'GuiService.SelectedObject', path: 'p', line: 3 }];
		writeFileSync(join(records, 'docs-x.json'), JSON.stringify({ total: 2, match: 1, failing: [{ name: 'y', page: 'GuiService:Select', note: 'it selects nothing' }], passing }));
		const [cat] = recordedCategories(records, { root, categories: [{ id: 'c', name: 'C', match: 'm', groups: [['old', 'Old', 'data/old.json'], ['new', 'New', 'data/new.json'], ['docs-x', 'Docs']] }] });
		assert.equal(cat.roblox, 'Roblox 0.750');
		assert.deepEqual(cat.groups[0], { name: 'Old', total: 1, match: 0, failing: [], passing: [], notMeasured: [{ name: '7,201 results over 3 scenes', reason: 'old-source', path: 'data/old.json' }] });
		assert.deepEqual([cat.groups[1].match, cat.groups[1].total], [1, 2]);
		assert.deepEqual(cat.groups[2].passing, passing);
		// (our own automation tool's capture counts too, and the page says what recorded it)
		assert.equal(cat.how, undefined);
		writeFileSync(join(root, 'data', 'new.json'), JSON.stringify({ studio: 'Roblox 0.751.0.1 client', source: 'studio-automation automation/new' }));
		const [tool] = recordedCategories(records, { root, categories: [{ id: 'c', name: 'C', match: 'm', groups: [['new', 'New', 'data/new.json']] }] });
		assert.deepEqual([tool.groups[0].match, tool.groups[0].total], [1, 2]);
		assert.match(tool.how[0], /^1 of the 1 groups of recorded results here uses a recording made with our own automation tool\. It injects code/);
		assert.equal(cat.groups[2].failing[0].note, 'it selects nothing');
	} finally {
		rmSync(root, { recursive: true, force: true });
	}
});

// A checkout with one docs file, docs/lamps.luau, whose first line is `first`, and its group's record
function docsCheckout(first) {
	const root = mkdtempSync(join(tmpdir(), 'r-interface-collect-markers-'));
	mkdirSync(join(root, 'native/src/engine/input/docs'), { recursive: true });
	mkdirSync(join(root, 'records'));
	writeFileSync(join(root, 'native/src/engine/input/docs/lamps.luau'), `${first}\n-- Lamps as documented.\nCase("Lamp.Face", "x", function() end)\n`);
	writeFileSync(join(root, 'native/src/engine/input/docs/prelude.luau'), '-- not a group\nlocal x = 1\n');
	writeFileSync(join(root, 'records', 'docs-lamps.json'), JSON.stringify({ total: 2, match: 1, failing: [{ name: 'b', page: 'Lamp.Range', path: 'p', line: 4 }], passing: [{ name: 'a', page: 'Lamp.Face', path: 'p', line: 3 }] }));
	return root;
}
const LAMP_CATEGORIES = [{ id: 'gui-docs', name: 'Documented behaviour: GUI', match: 'm', groups: [['docs-layout', 'Layout']] }, { id: 'play-docs', name: 'Documented behaviour: play', match: 'm', groups: [] }];
const LAMP_GROUP = ['docs-lamps', 'Lamps'];
const LAMP_MARK = '-- parity-page: category=play-docs group="Lamps"';
// The recorded categories as parity.json writes them, of a checkout docsCheckout made, the docs records beside a layout one
function recordedPage(root, categories) {
	writeFileSync(join(root, 'records', 'docs-layout.json'), JSON.stringify({ total: 1, match: 1, failing: [] }));
	return `${JSON.stringify(recordedCategories(join(root, 'records'), { root, categories: withMarkedGroups(categories, markedGroups(root)) }), null, '\t')}\n`;
}

test('a docs file named only by the marker at its top is a group of its category', () => {
	const root = docsCheckout(LAMP_MARK);
	try {
		assert.deepEqual(markedGroups(root), [{ category: 'play-docs', group: LAMP_GROUP, file: 'native/src/engine/input/docs/lamps.luau' }]);
		const page = JSON.parse(recordedPage(root, LAMP_CATEGORIES));
		assert.deepEqual(page.map((c) => c.groups.map((g) => [g.name, g.match, g.total])), [[['Layout', 1, 1]], [['Lamps', 1, 2]]]);
	} finally {
		rmSync(root, { recursive: true, force: true });
	}
});

test('the recorded categories read the same byte for byte whether CATEGORIES or a marker names a group, or both alike', () => {
	const byList = docsCheckout('');
	const byMarker = docsCheckout(LAMP_MARK);
	const listed = [LAMP_CATEGORIES[0], { ...LAMP_CATEGORIES[1], groups: [LAMP_GROUP] }];
	try {
		const before = recordedPage(byList, listed);
		assert.equal(recordedPage(byMarker, LAMP_CATEGORIES), before);
		assert.equal(recordedPage(byMarker, listed), before);
	} finally {
		rmSync(byList, { recursive: true, force: true });
		rmSync(byMarker, { recursive: true, force: true });
	}
	// (CATEGORIES's groups keep their places, so a page from before the markers reads the same: the markers' come after)
	const now = withMarkedGroups(CATEGORIES, markedGroups());
	now.forEach((cat, i) => assert.deepEqual(cat.groups.slice(0, CATEGORIES[i].groups.length), CATEGORIES[i].groups));
	assert.deepEqual(withMarkedGroups(CATEGORIES, []), CATEGORIES);
});

test('a group CATEGORIES lists and a marker names differently, or a marker of no category, stops the collect', () => {
	const listed = [{ id: 'play-docs', groups: [LAMP_GROUP] }, { id: 'gui-docs', groups: [] }];
	assert.throws(() => withMarkedGroups(listed, [{ category: 'play-docs', group: ['docs-lamps', 'Lights'], file: 'f' }]), /docs-lamps is \["docs-lamps","Lamps"\] in play-docs in CATEGORIES and \["docs-lamps","Lights"\] in play-docs by f's marker: make them say the same/);
	assert.throws(() => withMarkedGroups(listed, [{ category: 'gui-docs', group: LAMP_GROUP, file: 'f' }]), /make them say the same/);
	assert.throws(() => withMarkedGroups(listed, [{ category: 'sky', group: LAMP_GROUP, file: 'f' }]), /f names category sky, which is none of play-docs, gui-docs/);
	const root = docsCheckout('-- parity-page: category=play-docs group="Lights"');
	try {
		assert.throws(() => recordedPage(root, [LAMP_CATEGORIES[0], { ...LAMP_CATEGORIES[1], groups: [LAMP_GROUP] }]), /make them say the same/);
	} finally {
		rmSync(root, { recursive: true, force: true });
	}
});

test("a docs file's marker is read from the comments at its top, and one that is wrong stops the collect", () => {
	assert.deepEqual(docsMarker('-- Modes.\r\n-- parity-page: category=play-docs group="Modes, on a phone" device=touch cases=apart\r\nlocal x = 1\r\n', 'f'), { category: 'play-docs', group: 'Modes, on a phone', device: 'touch', cases: 'apart' });
	assert.equal(docsMarker('-- Modes.\nlocal x = 1\n', 'f'), null);
	assert.throws(() => docsMarker('local x = 1\n-- parity-page: category=play-docs group="M"\n', 'f'), /f:2: a parity-page marker goes in the comments at the top of its file/);
	assert.throws(() => docsMarker('-- parity-page: category=play-docs group="M"\n-- parity-page: category=play-docs group="N"\n', 'f'), /f:2: a second parity-page marker/);
	assert.throws(() => docsMarker('-- parity-page: category=play-docs\n', 'f'), /needs group=/);
	assert.throws(() => docsMarker('-- parity-page: category=play-docs group="M" device=phone\n', 'f'), /device= is touch, not phone/);
	assert.throws(() => docsMarker('-- parity-page: category=play-docs group="M" area=x\n', 'f'), /takes category=, group=, device=, cases=, not "area=x"/);
	// (every marker in this checkout reads)
	assert.ok(Array.isArray(markedGroups()));
});

test('documented members: a member matches only when a documented case that names it does, and counts in one group only', () => {
	const root = mkdtempSync(join(tmpdir(), 'r-interface-collect-coverage-'));
	try {
		const records = join(root, 'records');
		const dir = join(root, 'docs');
		mkdirSync(records);
		mkdirSync(dir);
		writeFileSync(join(records, 'docs-a.json'), JSON.stringify({
			total: 4,
			match: 1,
			passing: [{ name: 's1', page: 'GuiService.SelectedObject', path: 'a.luau', line: 4 }],
			failing: [{ name: 's2', page: 'GuiService:Select', path: 'a.luau', line: 9, note: 'it selects nothing' }, { name: 's3', page: 'GuiService.SelectedObject', path: 'a.luau', line: 12, note: 'x' }, { name: 's4', page: 'GuiService.TouchControlsEnabled', path: 'a.luau', line: 15, note: 'needs the scripts', needs: 'studio-install', not_run: true }],
		}));
		const scope = { category: { id: 'api-x', name: 'X API', match: 'm' }, groups: [{ name: 'GuiService', classes: ['GuiService'] }] };
		writeFileSync(join(dir, 'scope-x.json'), JSON.stringify(scope));
		writeFileSync(join(dir, 'members-x.json'), JSON.stringify({ source: 'creator-docs@abc', groups: [{ name: 'GuiService', members: ['GuiService.SelectedObject', 'GuiService:Select', 'GuiService.MenuIsOpen', 'GuiService.TouchControlsEnabled'] }] }));
		// (an enum value check is a lookup, not a behaviour: it covers nothing)
		writeFileSync(join(records, 'docs-enums.json'), JSON.stringify({ total: 1, match: 1, passing: [{ name: 'e', page: 'GuiService.MenuIsOpen', path: 'e.luau', line: 1 }], failing: [] }));
		const [cat] = coverageCategories(records, { dir });
		assert.equal(cat.roblox, "Roblox's API reference");
		const [g] = cat.groups;
		assert.deepEqual([g.match, g.total], [1, 4]);
		assert.deepEqual(g.passing, [{ name: 'GuiService.SelectedObject', path: 'a.luau', line: 4 }]);
		assert.deepEqual(g.failing, [
			{ name: 'GuiService:Select', note: 'it selects nothing', path: 'a.luau', line: 9 },
		]);
		assert.deepEqual(g.notMeasured, [
			{ name: 'GuiService.MenuIsOpen', reason: 'no-test', path: 'data/docs/members-x.json' },
			{ name: 'GuiService.TouchControlsEnabled', reason: 'needs-roblox', path: 'a.luau', line: 15 },
		]);
		// (a member nothing accepted can record says why; the list may not name one that has a case)
		writeFileSync(join(dir, 'not-recordable.json'), JSON.stringify({ 'GuiService.MenuIsOpen': 'Only a player can open it.' }));
		assert.deepEqual(coverageCategories(records, { dir })[0].groups[0].notMeasured[0], { name: 'GuiService.MenuIsOpen', reason: 'not-recordable', note: 'Only a player can open it.', path: 'data/docs/members-x.json' });
		writeFileSync(join(dir, 'not-recordable.json'), JSON.stringify({ 'GuiService:Select': 'x' }));
		assert.throws(() => coverageCategories(records, { dir }), /not-recordable\.json lists GuiService:Select, which has a case or is no member/);
		rmSync(join(dir, 'not-recordable.json'));
		// (a play session that names a member counts for it as a documented case does; one that names no member stops the collect)
		const session = (list, name) => coverageCategories(records, { dir, played: coveringPlays({ groups: [{ name: 'Input', passing: [], failing: [], notMeasured: [], [list]: [{ name: 'p', path: 'p.luau', line: 3 }] }] }, { 'Input/p': { covers: [name] } }) })[0].groups[0];
		assert.deepEqual(session('passing', 'GuiService.MenuIsOpen').passing[1], { name: 'GuiService.MenuIsOpen', path: 'p.luau', line: 3 });
		assert.deepEqual(session('failing', 'GuiService.MenuIsOpen').failing[1], { name: 'GuiService.MenuIsOpen', note: 'the play session "p" goes otherwise', path: 'p.luau', line: 3 });
		assert.throws(() => session('passing', 'GuiService.Missing'), /covers GuiService\.Missing, which is no documented member/);
		// (a member in two scopes, or a members file behind its scope, stops the collect)
		writeFileSync(join(dir, 'scope-y.json'), JSON.stringify({ ...scope, category: { id: 'api-y', name: 'Y', match: 'm' } }));
		writeFileSync(join(dir, 'members-y.json'), JSON.stringify({ source: 'creator-docs@abc', groups: [{ name: 'GuiService', members: ['GuiService:Select'] }] }));
		assert.throws(() => coverageCategories(records, { dir }), /GuiService:Select is in scope-x\.json \/ GuiService and in scope-y\.json \/ GuiService/);
		writeFileSync(join(dir, 'members-y.json'), JSON.stringify({ source: 'creator-docs@abc', groups: [{ name: 'Other', members: [] }] }));
		assert.throws(() => coverageCategories(records, { dir }), /members-y\.json does not have scope-y\.json's groups/);
	} finally {
		rmSync(root, { recursive: true, force: true });
	}
});

test("every text the scene tools write when there is nothing to compare is one of the page's reasons, and an unknown one stops the collect", () => {
	const texts = [...Object.values(NOT_RUN).map((t) => (typeof t === 'function' ? t(['Michroma']) : t)), ...loadPublished().filter((p) => !p.data.recorded).map((p) => p.data.why)];
	for (const text of texts) assert.ok(Object.hasOwn(NOT_MEASURED, sceneReason(text).reason), text);
	assert.deepEqual(sceneReason(NOT_RUN.family(['Michroma'])), { reason: 'needs-font' });
	assert.equal(sceneReason('not recorded in Studio yet').reason, 'no-recording');
	assert.equal(sceneReason("Studio drew this picture's text on quarter pixels in that session, and r-interface draws whole pixels: it has to be recorded again").reason, 'recording-unclear');
	// (a scene r-interface fails to run or draw differs)
	assert.equal(sceneReason('r-interface failed: it stopped'), null);
	assert.equal(sceneReason('not drawn'), null);
	assert.throws(() => sceneReason('waits for a rule'), /"waits for a rule" is no reason the page knows/);
});

test('every scope file has the members file members.mjs writes for it: the same groups, from a pinned creator-docs commit', () => {
	for (const file of scopeFiles()) {
		const scope = JSON.parse(readFileSync(file, 'utf8'));
		const members = JSON.parse(readFileSync(membersFileOf(file), 'utf8'));
		assert.deepEqual(members.groups.map((g) => g.name), scope.groups.map((g) => g.name), file);
		assert.match(members.source, /^creator-docs@[0-9a-f]{40}$/, file);
		assert.ok(members.groups.every((g) => g.members.length > 0), file);
	}
});

test('members.mjs reads a reference file\'s members, tags, deprecation and security', () => {
	const yaml = [
		'name: X', 'type: class', 'tags: []', 'properties:',
		'  - name: X.A', '    summary: |', '      text', '    tags: []', "    deprecation_message: ''", '    security:', '      read: None', '      write: PluginSecurity',
		'  - name: X.B', '    tags:', '      - Hidden', '      - NotScriptable', "    deprecation_message: ''", '    security:', '      read: RobloxScriptSecurity',
		'methods:', '  - name: X:C', '    tags:', '      - Deprecated', '    deprecation_message: |', '      Old.', '    security: None',
		'events: []', 'callbacks: []',
	].join('\n');
	assert.deepEqual(parseReference(yaml), [
		{ name: 'X.A', kind: 'properties', tags: [], deprecated: false, security: 'None' },
		{ name: 'X.B', kind: 'properties', tags: ['Hidden', 'NotScriptable'], deprecated: false, security: 'RobloxScriptSecurity' },
		{ name: 'X:C', kind: 'methods', tags: ['Deprecated'], deprecated: true, security: 'None' },
	]);
});

test('members.mjs drops the quotes creator-docs puts around a name, and an enum item counts with or without Enum.', () => {
	const yaml = ['name: AutomaticSize', 'type: enum', 'items:', "  - name: 'Y'", '    summary: |', '      text', '    value: 2', '    tags: []', '  - name: "N"', '    tags: []'].join('\n');
	assert.deepEqual(parseReference(yaml).map((m) => [m.name, m.value]), [['Y', 2], ['N', undefined]]);
	assert.equal(memberKey('Enum.UIFlexAlignment.Fill'), memberKey('UIFlexAlignment.Fill'));
	assert.equal(memberKey('TextBox:CaptureFocus'), memberKey('TextBox.CaptureFocus'));
	for (const file of scopeFiles()) assert.doesNotMatch(readFileSync(membersFileOf(file), 'utf8'), /\.['"]/, file);
});

test('members.mjs --enum-cases writes a case per usable enum item with its documented value, once per enum', () => {
	const docs = mkdtempSync(join(tmpdir(), 'enum-cases-'));
	try {
		const dir = join(docs, 'content', 'en-us', 'reference', 'engine', 'enums');
		mkdirSync(dir, { recursive: true });
		const item = (name, value, extra = []) => [`  - name: ${name}`, '    summary: |', '      text', `    value: ${value}`, '    tags: []', ...extra];
		writeFileSync(join(dir, 'Side.yaml'), ['name: Side', 'type: enum', 'items:', ...item('Left', 0), ...item('Right', 1), ...item('Old', 2, ["    deprecation_message: |", '      Gone.']), ...item('Skip', 3)].join('\n'));
		const scope = { groups: [{ enums: ['Side'] }, { enums: ['Side'] }], exclude: [{ pattern: 'Enum\\.Side\\.Skip' }] };
		const lines = enumCases([scope], docs, 'abc').split('\n').filter((l) => l.startsWith('Item('));
		assert.deepEqual(lines, ['Item("Side", "Left", 0)', 'Item("Side", "Right", 1)']);
	} finally {
		rmSync(docs, { recursive: true, force: true });
	}
});

test('Play: each Studio probe with no answer is a case of its group, not measured', () => {
	const k = kit({ played: { 'Boot/joins': { lines: ['spawns: R15, a root', 'stands: root at 0.00 3.00 0.00'] }, 'Boot/walks': { lines: [] }, 'Input/studio': { note: 'x' } } });
	try {
		writeFileSync(join(k.root, PROBES_FILE), ['local Probes = {}', 'Probe("Boot", "loads", "https://x", "none", function()', '\treturn "y"', 'end)', 'return Probes'].join('\n'));
		const boot = playCategory(k.records, sites(), { ...k, causes: {} }).category.groups.find((g) => g.name === 'Boot');
		assert.deepEqual([boot.match, boot.total], [1, 3]);
		assert.deepEqual(boot.notMeasured, [{ name: 'loads', reason: 'no-recording', path: PROBES_FILE, line: 2 }]);
		writeFileSync(join(k.root, PROBES_FILE), 'Probe("Nowhere", "x", "u", "none", function() end)\n');
		assert.throws(() => playCategory(k.records, sites(), { ...k, causes: {} }), /names the group Nowhere/);
		writeFileSync(join(k.root, PROBES_FILE), 'Probe("Boot", "joins", "u", "none", function() end)\n');
		assert.throws(() => playCategory(k.records, sites(), { ...k, causes: {} }), /Boot already has a case named joins/);
	} finally {
		rmSync(k.root, { recursive: true, force: true });
	}
});

test('Play: a probe Studio answered is compared as a step is, within its tolerance', () => {
	const key = 'Boot/loads';
	const boot = (line, { tol = 0.3, left, installed, ran = { [key]: { line } }, source = 'studio-public-api x', own = {} } = {}) => {
		const k = kit({ played: { 'Boot/joins': { lines: ['spawns: R15, a root', 'stands: root at 0.00 3.00 0.00'] }, 'Boot/walks': { lines: [] }, 'Input/studio': { note: 'x' } } });
		try {
			writeFileSync(join(k.root, PROBES_FILE), 'Probe("Boot", "loads", "https://x", "none", function()\n');
			writeFileSync(join(k.root, 'tools/play/probe-cases.json'), JSON.stringify({ [key]: { tol, left } }));
			writeFileSync(join(k.root, 'data/studio/play/probes.json'), JSON.stringify({ source, studio: 'Roblox Studio 0.751.630.1', probes: { [key]: { line: 'rose 7.20', ...own } } }));
			const record = JSON.parse(readFileSync(join(k.records, 'play.json'), 'utf8'));
			writeFileSync(join(k.records, 'play.json'), JSON.stringify({ ...record, probes: ran }));
			const { category, results } = playCategory(k.records, sites(), { ...k, causes: {}, installed });
			const group = category.groups.find((g) => g.name === 'Boot');
			return { passes: group.passing.some((c) => c.name === 'loads'), failing: group.failing.find((c) => c.name === 'loads'), away: group.notMeasured, result: results.Boot?.loads, how: category.how ?? [], roblox: category.roblox };
		} finally {
			rmSync(k.root, { recursive: true, force: true });
		}
	};
	assert.deepEqual((({ passes, failing, result }) => ({ passes, failing, result }))(boot('rose 7.31')), { passes: true, failing: undefined, result: { lines: ['rose 7.20'], differ: [] } });
	assert.deepEqual(boot('rose 7.80').result, { lines: ['rose 7.20'], differ: [[0, 'rose 7.80']] });
	assert.equal(boot('rose 7.21', { tol: 0 }).passes, false);
	assert.equal(boot('fell 7.20').passes, false);
	assert.deepEqual(boot('', { ran: { [key]: { error: 'no line' } } }).result.differ, [[0, 'error no line']]);
	assert.equal(boot('', { ran: { [key]: { note: 'not built: r-interface play runs one client' } } }).failing.note, 'r-interface play runs one client');
	assert.deepEqual(boot('', { ran: { [key]: { note: 'needs Studio' } } }).away, [{ name: 'loads', reason: 'needs-roblox', path: PROBES_FILE, line: 1 }]);
	const installed = { groups: { [PLAY_GROUP]: { cases: { [key]: { result: 'pass' } } } }, stale: [] };
	assert.equal(boot('', { installed, ran: { [key]: { note: 'needs Studio' } } }).passes, true);
	assert.equal(boot('rose 0.00', { installed }).passes, false);
	assert.throws(() => boot('', { ran: {} }), /has no probe Boot\/loads/);
	assert.throws(() => boot('rose 7.20', { source: 'a simulator' }), /names no allowed source/);
	// (a probe our own automation tool recorded names its own source and build, is scored, and the category says how many were)
	const automated = boot('rose 7.31', { own: { source: 'studio-automation automation/client/play_probe_001/20261218T112356Z', studio: 'Roblox Studio 0.751.0.7511587' } });
	assert.equal(automated.passes, true);
	assert.match(automated.how.join(' '), /1 of the 4 recorded cases here uses a recording made with our own automation tool\. It injects code /);
	assert.match(automated.roblox, /0\.751/);
	// (a probe's own source that is no allowed one is not measured, whatever the file names)
	assert.equal(boot('rose 7.31', { own: { source: 'a simulator' } }).away.map((c) => c.reason).join(), 'old-source');
	assert.throws(() => boot('rose 7.31', { own: { studio: 'somewhere' } }), /names no Roblox Studio build/);
	// (takes further apart than the tolerance settle nothing, whichever of them r-interface reads as)
	const apart = boot('rose 7.31', { own: { line: undefined, disagree: ['rose 7.20', 'rose 7.80'] } });
	assert.deepEqual([apart.passes, apart.failing, apart.away.map((c) => c.reason).join()], [false, undefined, 'recordings-disagree']);
	assert.throws(() => boot('rose 7.31', { own: { line: undefined, disagree: ['rose 7.20', 'rose 7.30'] } }), /says its takes disagree, and they don't/);
	// (one nothing can record says why, and may not have a recording after all)
	assert.deepEqual(boot('', { left: 'Only the player can.', own: { line: undefined } }).away, [{ name: 'loads', reason: 'not-recordable', note: 'Only the player can.', path: PROBES_FILE, line: 1 }]);
	assert.throws(() => boot('rose 7.20', { left: 'Only the player can.' }), /says why nothing records Boot\/loads, which has a recording/);
	assert.throws(() => boot('rose 7.31', { own: { disagree: ['rose 7.20', 'rose 7.80'] } }), /says its takes disagree, and they don't/);
});

test('the Studio probes name Play groups, each name once, each with a docs source', () => {
	const text = readFileSync(join(ROOT, PROBES_FILE), 'utf8');
	const probes = studioProbes(text);
	const groups = new Set(loadScenarios().groups);
	assert.ok(probes.length > 0);
	for (const p of probes) assert.ok(groups.has(p.group), `${PROBES_FILE}:${p.line}: ${p.group}`);
	assert.equal(new Set(probes.map((p) => `${p.group}/${p.name}`)).size, probes.length);
	// (every Probe line is one the collect reads: a call it can't read would never count)
	assert.equal(probes.length, text.split('\n').filter((l) => /^\s*Probe\(/.test(l)).length);
	// (each probe's source is a reference page, named or written out, and input comes only from the documented CreateVirtualInput)
	const docs = new Set([...text.matchAll(/^local ([A-Z_]+) = "https:\/\/create\.roblox\.com\/docs\/[^"]+"$/gm)].map((m) => m[1]));
	for (const line of text.split(/\r?\n/).filter((l) => /^Probe\(/.test(l))) {
		const source = /^Probe\("[^"]+", "[^"]+", ([A-Z_]+|"[^"]+")/.exec(line)?.[1] ?? '';
		assert.ok(docs.has(source) || /^"https:\/\/create\.roblox\.com\/docs\//.test(source), `${PROBES_FILE}: ${line.slice(0, 80)}`);
	}
	assert.doesNotMatch(text, /VirtualInputManager\s*[:.]/);
});
