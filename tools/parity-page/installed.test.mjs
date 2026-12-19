// node --test tools/parity-page/
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { GROUPS, SOURCES, STUDIO_AREAS, enginePin, exportedText, toRun } from './check-installed.mjs';
import { loadPublished } from '../studio-recordings/run.mjs';
import { coverageCategories, recordedCategories } from './collect.mjs';
import { INSTALLED_FILE, NEEDS, installedGroup, loadInstalled, sourceDigest, withInstalled } from './installed.mjs';
import { renderSite, validate } from './render.mjs';

const REPO = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const PIN = { 'r-engine': 'a'.repeat(40) };
const NOTE = 'not run: no Studio install on this runner';
const CAMERA = [{ path: 'modes.luau' }, { path: 'prelude.luau' }, { path: 'input', skip: '^docs/|tests\\.rs$' }];
const FONT = [{ path: 'text.luau' }, { path: 'prelude.luau' }, { path: 'text' }];
const CONFIG = { 'docs-modes': CAMERA, 'docs-text': FONT };
const missed = (name, extra = {}) => ({ name, page: 'Camera.CameraType', path: 'modes.luau', line: 1, needs: NEEDS, not_run: true, note: NOTE, ...extra });
const ran = (name, extra = {}) => ({ name, page: 'Camera.CameraType', path: 'modes.luau', line: 1, needs: NEEDS, ...extra });

function put(root, path, text) {
	mkdirSync(dirname(join(root, path)), { recursive: true });
	writeFileSync(join(root, path), text);
}

// A checkout with a camera group and a font group, and the record of a run on a PC: the camera group's `passing` and `failing` cases,
// and a font case that passes
function checkout(passing, failing, body) {
	const root = mkdtempSync(join(tmpdir(), 'r-interface-installed-test-'));
	try {
		for (const [path, text] of [['modes.luau', 'Case(1)\nCase(2)\n'], ['text.luau', 'Case(3)\n'], ['prelude.luau', 'local Case\n'], ['input/mod.rs', 'fn key() {}\n'], ['input/touch/tap.rs', 'fn tap() {}\n'], ['input/tests.rs', '// t\n'], ['input/docs/modes.luau', '-- c\n'], ['text/mod.rs', 'fn measure() {}\n']]) put(root, path, text);
		const from = { root, commit: 'b'.repeat(40), pins: PIN, studio: '0.751.0.1', date: '2026-12-18' };
		const groups = {
			'docs-modes': installedGroup('docs-modes', { passing, failing }, { ...from, sources: CAMERA }),
			'docs-text': installedGroup('docs-text', { passing: [ran('font')], failing: [] }, { ...from, date: '2026-12-19', sources: FONT }),
		};
		put(root, INSTALLED_FILE, JSON.stringify({ schema: 1, repo: 'r-interface', groups }));
		body(root, groups);
	} finally {
		rmSync(root, { recursive: true, force: true });
	}
}
const load = (root, pins = PIN, sources = CONFIG) => loadInstalled({ root, pins, sources });
const RUN = { studio: '0.751.0.1', date: '2026-12-18', commit: 'b'.repeat(40) };

test('a case CI could not run for lack of an install counts as the PC found it, and names the run', () => {
	checkout([ran('one')], [ran('two', { note: 'the camera moves' })], (root) => {
		const record = { total: 3, match: 1, passing: [{ name: 'zero', path: 'modes.luau' }], failing: [missed('one'), missed('two')] };
		const got = withInstalled(record, 'docs-modes', load(root));
		assert.deepEqual([got.match, got.total], [2, 3]);
		assert.deepEqual(got.passing.map((c) => [c.name, c.installed]), [['zero', undefined], ['one', RUN]]);
		assert.deepEqual(got.failing.map((c) => [c.name, c.note, c.installed]), [['two', "in the maintainers' run: the camera moves", RUN]]);
		assert.equal(got.notRun, undefined);
		// (with no record of the group, they are not run here: in neither the matches nor the misses, each with its reason)
		for (const none of [withInstalled(record, 'docs-other', load(root)), withInstalled(record, 'docs-modes', null)]) {
			assert.deepEqual([none.match, none.total, none.failing], [1, 1, []]);
			assert.deepEqual(none.notRun, ['one', 'two'].map((name) => ({ name, reason: `${NOTE}; no maintainers' run has recorded it`, path: 'modes.luau', line: 1 })));
		}
	});
});

test("a case CI ran keeps CI's result: a CI fail beats the record", () => {
	checkout([ran('one'), ran('two'), ran('three')], [], (root) => {
		const failing = [ran('one', { note: 'differs' }), missed('two', { needs: undefined }), missed('three', { not_run: undefined })];
		const record = { total: 3, match: 0, passing: [], failing };
		assert.equal(withInstalled(record, 'docs-modes', load(root)), record);
	});
});

test('a stale record does not count, and says why', () => {
	checkout([ran('one')], [], (root) => {
		const record = { total: 1, match: 0, passing: [], failing: [missed('one')] };
		const stale = (installed) => installed.stale.map((s) => [s.group, s.cases, s.why]);
		const repinned = load(root, { 'r-engine': 'c'.repeat(40) });
		assert.deepEqual(stale(repinned), [['docs-modes', ['one'], 'the r-engine pin changed'], ['docs-text', ['font'], 'the r-engine pin changed']]);
		const notRun = (installed) => withInstalled(record, 'docs-modes', installed).notRun?.map((c) => c.reason);
		assert.deepEqual(notRun(repinned), [`${NOTE}; the maintainers' run is out of date (the r-engine pin changed)`]);
		// (the same text with other line ends is the same case)
		put(root, 'modes.luau', 'Case(1)\r\nCase(2)\r\n');
		assert.deepEqual(stale(load(root)), []);
		put(root, 'modes.luau', 'Case(1)\nCase(3)\n');
		assert.deepEqual(stale(load(root)), [['docs-modes', ['one'], 'modes.luau changed']]);
		assert.deepEqual(notRun(load(root)), [`${NOTE}; the maintainers' run is out of date (modes.luau changed)`]);
		rmSync(join(root, 'modes.luau'));
		assert.equal(load(root).stale.length, 1);
	});
});

test('code a group runs through makes that group stale and no other; its shared helpers, every group that has them', () => {
	checkout([ran('one')], [], (root) => {
		const stale = () => load(root).stale.map((s) => `${s.group}: ${s.why}`);
		// (the tests and case files inside the folder are none of the code)
		put(root, 'input/tests.rs', '// other\n');
		put(root, 'input/docs/modes.luau', '-- other\n');
		assert.deepEqual(stale(), []);
		put(root, 'input/touch/tap.rs', 'fn tap() { todo!() }\n');
		assert.deepEqual(stale(), ['docs-modes: input changed']);
		put(root, 'input/touch/tap.rs', 'fn tap() {}\n');
		assert.deepEqual(stale(), []);
		put(root, 'input/new.rs', '');
		assert.deepEqual(stale(), ['docs-modes: input changed']);
		rmSync(join(root, 'input/new.rs'));
		put(root, 'text/mod.rs', 'fn measure() { todo!() }\n');
		assert.deepEqual(stale(), ['docs-text: text changed']);
		put(root, 'prelude.luau', 'local Case = 1\n');
		assert.deepEqual(stale(), ['docs-modes: prelude.luau changed', 'docs-text: prelude.luau and text changed']);
	});
	checkout([ran('one')], [], (root) => {
		// (a group whose configuration names another folder, or none, was not checked against it)
		assert.deepEqual(load(root, PIN, { ...CONFIG, 'docs-modes': [...CAMERA, { path: 'text' }] }).stale.map((s) => s.why), ['text changed']);
		assert.deepEqual(load(root, PIN, { 'docs-text': FONT }).stale.map((s) => s.group), ['docs-modes']);
	});
});

test('a digest is of what the repository publishes: a record made in a checkout that holds more is current in the published tree', () => {
	const root = mkdtempSync(join(tmpdir(), 'r-interface-installed-test-'));
	const shown = mkdtempSync(join(tmpdir(), 'r-interface-installed-test-'));
	try {
		// (a stand-in for an export: it leaves out the lines that say `private` and the file kept.rs)
		const publicText = (path, bytes) => (path === 'input/kept.rs' ? null : Buffer.from(bytes.toString().split('\n').filter((line) => !line.includes('private')).join('\n')));
		const files = { 'modes.luau': 'Case(1)\n', 'prelude.luau': 'local Case\n', 'input/mod.rs': 'fn key() {}\n// private: a note\n', 'input/kept.rs': 'fn kept() {}\n' };
		for (const [path, text] of Object.entries(files)) {
			put(root, path, text);
			const published = publicText(path, Buffer.from(text));
			if (published) put(shown, path, published);
		}
		const from = { root, commit: 'b'.repeat(40), pins: PIN, studio: '0.751.0.1', date: '2026-12-18', sources: CAMERA };
		const made = installedGroup('docs-modes', { passing: [ran('one', { numbers: [1.5, 'a line'] })], failing: [] }, { ...from, publicText });
		assert.deepEqual(made.cases.one, { result: 'pass', numbers: [1.5, 'a line'] });
		const record = JSON.stringify({ schema: 1, repo: 'r-interface', groups: { 'docs-modes': made } });
		put(root, INSTALLED_FILE, record);
		put(shown, INSTALLED_FILE, record);
		const stale = (at, text) => loadInstalled({ root: at, pins: PIN, sources: { 'docs-modes': CAMERA }, publicText: text }).stale.map((s) => s.why);
		assert.deepEqual(stale(shown), []);
		assert.deepEqual(stale(root, publicText), []);
		// (hashed as it is, the checkout that holds more differs)
		assert.deepEqual(stale(root), ['input changed']);
		// (what is not published is no change; what is published is)
		put(root, 'input/mod.rs', 'fn key() {}\n// private: another note\n');
		put(root, 'input/kept.rs', 'fn kept() { todo!() }\n');
		assert.deepEqual(stale(root, publicText), []);
		put(root, 'input/mod.rs', 'fn key() { todo!() }\n// private: another note\n');
		assert.deepEqual(stale(root, publicText), ['input changed']);
		assert.throws(() => installedGroup('docs-modes', { passing: [ran('one')], failing: [] }, { ...from, sources: [{ path: 'input/kept.rs' }], publicText }), /no input\/kept\.rs/);
		put(root, 'input/Cargo.toml', '');
		assert.throws(() => stale(root, publicText), /a Cargo file is no source/);
		assert.throws(() => sourceDigest(root, { path: INSTALLED_FILE }), /no source of its own groups/);
	} finally {
		rmSync(root, { recursive: true, force: true });
		rmSync(shown, { recursive: true, force: true });
	}
});


test('the command runs the groups with no current record, every one, or the one asked for', () => {
	const groups = { a: {}, b: {}, c: {} };
	const installed = { groups: { a: {} }, stale: [{ group: 'b' }] };
	assert.deepEqual(toRun(installed, {}, groups), ['b', 'c']);
	assert.deepEqual(toRun(null, {}, groups), ['a', 'b', 'c']);
	assert.deepEqual(toRun(installed, { all: true }, groups), ['a', 'b', 'c']);
	assert.deepEqual(toRun(installed, { only: 'a' }, groups), ['a']);
	assert.throws(() => toRun(installed, { only: 'd' }, groups), /no group d/);
});

test('a case the record does not have does not count', () => {
	checkout([ran('one')], [], (root) => {
		const got = withInstalled({ total: 2, match: 0, passing: [], failing: [missed('one'), missed('new')] }, 'docs-modes', load(root));
		assert.deepEqual([got.match, got.total, got.failing], [1, 1, []]);
		assert.deepEqual(got.notRun, [{ name: 'new', reason: `${NOTE}; the maintainers' run did not record it`, path: 'modes.luau', line: 1 }]);
	});
});

test('a record holds only cases that need an install, one result a name, and none that did not run', () => {
	checkout([ran('one'), ran('twice'), { name: 'plain', path: 'modes.luau' }], [ran('twice', { note: 'n' })], (root, groups) => {
		assert.deepEqual(Object.fromEntries(Object.entries(groups['docs-modes'].cases).map(([k, v]) => [k, v.result])), { one: 'pass', twice: 'fail' });
		const from = { root, commit: 'b'.repeat(40), pins: PIN, studio: '0.751.0.1', date: '2026-12-18' };
		assert.equal(installedGroup('docs-x', { passing: [{ name: 'plain' }], failing: [] }, from), null);
		assert.throws(() => installedGroup('docs-x', { passing: [ran('one')], failing: [] }, from), /name its sources/);
		assert.throws(() => installedGroup('docs-x', { passing: [ran('one')], failing: [] }, { ...from, sources: [{ path: 'gone' }] }), /no gone/);
		put(root, INSTALLED_FILE, JSON.stringify({ schema: 1, repo: 'r-interface', groups: { 'docs-modes': { cases: {} } } }));
		assert.throws(() => load(root), /not valid/);
		rmSync(join(root, INSTALLED_FILE));
		assert.equal(load(root), null);
	});
	assert.throws(() => checkout([], [missed('one')], () => {}), /did not run/);
});

test("r-interface's groups name sources and tests that exist, and every case file that needs an install has one", () => {
	// (every record names both pins, so a change to either puts it out of date)
	assert.deepEqual(Object.keys(enginePin()), ['r-engine', 'r-object']);
	for (const rev of Object.values(enginePin())) assert.match(rev, /^[0-9a-f]{40}$/);
	const tests = readFileSync(join(REPO, 'native/src/engine/input/docs_tests.rs'), 'utf8');
	for (const [id, g] of Object.entries(GROUPS)) {
		for (const source of g.sources) assert.ok(sourceDigest(REPO, source), `${id}: ${source.path}`);
		if (g.area) assert.equal(id, `studio-${g.area}`);
		else if (g.play) assert.equal(id, 'play-studio');
		else assert.match(tests, new RegExp(`fn ${g.test}\\(\\) \\{\\s+docs(?:_on|_each)?\\(Some\\("${id.slice(5)}"\\)`), id);
	}
	const docs = join(REPO, 'native/src/engine/input/docs');
	const need = readdirSync(docs).filter((f) => f !== 'prelude.luau' && /^Install\(|\binstall = true\b|\bfont = "studio"/m.test(readFileSync(join(docs, f), 'utf8'))).map((f) => `docs-${f.slice(0, -5)}`);
	assert.deepEqual(need.sort(), Object.keys(SOURCES).filter((id) => id.startsWith('docs-')).sort());
	// (and a group for every area of Studio recordings)
	assert.deepEqual([...new Set(loadPublished().map((p) => p.area))].sort(), [...STUDIO_AREAS].sort());
	assert.ok(!existsSync(join(REPO, INSTALLED_FILE)) || loadInstalled({ root: REPO, pins: enginePin(), sources: SOURCES }));
});

test('the page counts them in its bars, gives their number apart, marks each and names the runs', () => {
	checkout([ran('one')], [], (root) => {
		const records = join(root, 'records');
		const dir = join(root, 'docs');
		put(root, 'records/docs-modes.json', JSON.stringify({ total: 2, match: 1, passing: [{ name: 'zero', page: 'Camera.Focus', path: 'modes.luau' }], failing: [missed('one')] }));
		put(root, 'records/docs-text.json', JSON.stringify({ total: 1, match: 0, passing: [], failing: [missed('font', { page: 'Camera.CFrame' })] }));
		put(root, 'docs/scope-x.json', JSON.stringify({ category: { id: 'api-x', name: 'X API', match: 'm' }, groups: [{ name: 'Camera', classes: ['Camera'] }] }));
		put(root, 'docs/members-x.json', JSON.stringify({ source: 'creator-docs@abc', groups: [{ name: 'Camera', members: ['Camera.CameraType', 'Camera.Focus', 'Camera.CFrame'] }] }));
		const installed = load(root);
		const categories = [
			...recordedCategories(records, { root, installed, categories: [{ id: 'c', name: 'C', match: 'm', groups: [['docs-modes', 'Modes'], ['docs-text', 'Text']] }] }),
			...coverageCategories(records, { dir, installed }),
		];
		assert.deepEqual(categories.map((c) => c.groups.map((g) => [g.match, g.passing.filter((p) => p.installed).length])), [[[2, 1], [1, 1]], [[3, 2]]]);
		const data = { schema: 1, engine: 'r-interface', repo: 'o/r-interface', commit: 'd'.repeat(40), measured: '2026-12-18T00:00:00Z', categories };
		assert.deepEqual(validate(data), []);
		const broken = structuredClone(data);
		broken.categories[0].groups[0].passing[1].installed = true;
		assert.ok(validate(broken).length > 0);
		const pages = Object.fromEntries(renderSite(data).map((p) => [p.dir, p.html]));
		for (const [at, n] of [['', 2], ['c/', 2], ['c/modes/', 1], ['api-x/camera/', 2]]) assert.match(pages[at], new RegExp(`${n} checked in the maintainers' run`), at);
		assert.equal(pages['c/modes/'].match(/class="installed"/g).length, 1);
		assert.equal(pages['c/modes/'].match(/bbbbbbb, 2026-12-1\d/g).length, 1);
		// (two groups' runs, each named)
		assert.deepEqual(pages['api-x/camera/'].match(/bbbbbbb, 2026-12-1\d/g), ['bbbbbbb, 2026-12-18', 'bbbbbbb, 2026-12-19']);
	});
});
