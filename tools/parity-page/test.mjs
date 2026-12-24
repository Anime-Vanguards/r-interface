// node --test tools/parity-page/test.mjs
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { gunzipSync, gzipSync } from 'node:zlib';
import { build } from './build.mjs';
import { ENGINES, STATE_COLORS, caseAnchors, marked, percent, renderSite, renderSummarySvg, siteTotals, slug, slugs, totals, validate, validateResults } from './render.mjs';
import { COUNTING, MEANINGS, NOT_APPLICABLE, NOT_MEASURED, OLD_STATES, STATES, automationNote, hidesState, notApplicable, notMeasured, parseNotMeasured, reasonText } from './states.mjs';

const SHA = '0123456789abcdef0123456789abcdef01234567';

const sample = () => ({
	schema: 2,
	engine: 'r-engine',
	repo: 'owner/r-engine',
	commit: SHA,
	version: '1.2.3',
	measured: '2026-12-03T10:00:00Z',
	categories: [{
		id: 'script-api',
		name: 'Script API <b>',
		match: 'Exact output.',
		groups: [
			{ name: 'Signals', total: 10, match: 10, failing: [] },
			{ name: 'Tweens', total: 5, match: 3, failing: [{ name: 'tween "x"', path: 'tools/parity/probes/tween x.luau' }], notMeasured: [{ name: 'late', reason: 'no-recording' }] },
		],
	}],
});

// A group whose cases have results: two that differ (one of them without counts) and two that match
const rich = () => {
	const data = sample();
	data.categories[0].groups.push({
		name: 'Client and server',
		total: 4,
		match: 2,
		failing: [{ name: 'clips_2', path: 'p/clips_2.luau', match: 2, total: 4 }, { name: 'broken', path: 'p/broken.luau', note: 'it stops with an error' }],
		passing: [{ name: 'lists', path: 'p/lists.luau' }, { name: 'zz', path: 'p/zz.luau' }],
	});
	return data;
};

const results = () => ({
	schema: 2,
	engine: 'r-engine',
	commit: SHA,
	categories: {
		'script-api': {
			'Client and server': {
				clips_2: { lines: ['a 1', 'Length 1.2333333', 'c', 'd <x>'], differ: [[1, 'Length 1.2333334'], [3, null]] },
				lists: { lines: ['x', 'y'], differ: [] },
			},
		},
	},
});

const pageAt = (pages, dir) => {
	const page = pages.find((p) => p.dir === dir);
	assert.ok(page, `no page ${dir} among ${pages.map((p) => p.dir).join(', ')}`);
	return page.html;
};

test('percent rounds down and never shows 100% for a miss', () => {
	assert.equal(percent(999, 1000), '99.9%');
	assert.equal(percent(9999, 10000), '99.9%');
	assert.equal(percent(10, 10), '100%');
	assert.equal(percent(1, 3), '33.3%');
	assert.equal(percent(0, 0), '0%');
	assert.equal(percent(0, 7), '0%');
});

test('validate accepts the samples and rejects bad counts and case lists', () => {
	assert.deepEqual(validate(sample()), []);
	assert.deepEqual(validate(rich()), []);
	const check = (change, error, data = rich()) => { change(data.categories[0].groups, data); assert.match(validate(data).join('\n'), error); };
	check((g) => { g[1].match = 6; }, /bad counts/);
	check((g, data) => { data.schema = 1; }, /schema is 1, expected 2/);
	check((g) => { g[2].passing.push({ name: 'three' }); }, /more matching cases listed than counted/);
	check((g) => { g[2].passing = [{ path: 'x' }]; }, /a case under Matches has no name/);
	check((g) => { g[2].passing = 'lists'; }, /passing is not a list/);
	check((g) => { g[2].failing[1].path = 3; }, /case broken has a bad path/);
	check((g) => { g[2].failing[1].url = 'http://example.com'; }, /case broken has a bad url/);
});

test('a total is what matches, what differs and what isn\'t measured, each case once', () => {
	const check = (change, error) => { const data = rich(); change(data.categories[0].groups); assert.match(validate(data).join('\n'), error); };
	check((g) => { g[1].total = 6; }, /3 matches, 1 that differ and 1 not measured are not its total of 6/);
	check((g) => { g[1].total = 4; }, /not its total of 4/);
	check((g) => { g[1].failing = []; }, /not its total/);
	check((g) => { delete g[1].notMeasured; }, /not its total/);
	// (a case that doesn't apply is never in it, and a case is in one state)
	check((g) => { g[2].total = 5; g[2].notMeasured = [{ name: 'zz', reason: 'no-test' }]; }, /case zz is under both Matches and Not measured/);
	check((g) => { g[2].notMeasured = {}; }, /notMeasured is not a list of cases/);
	const t = totals(rich().categories[0]);
	assert.deepEqual(t, { match: 15, close: 0, differ: 3, notMeasured: 1, total: 19, notApplicable: 0 });
	assert.equal(t.match + t.differ + t.notMeasured, t.total);
});

test('a state or a reason that is not in states.mjs is refused, in the data and where a collector names one', () => {
	const check = (change, error, engine = 'r-engine') => { const data = { ...rich(), engine }; change(data.categories[0].groups[1], data); assert.match(validate(data).join('\n'), error); };
	check((g) => { g.notMeasured[0].reason = 'waits for a take'; }, /case late gives "waits for a take", which is no reason for Not measured/);
	check((g) => { g.notMeasured[0].reason = 'networking'; }, /no reason for Not measured/);
	check((g) => { delete g.notMeasured[0].reason; }, /gives "undefined"/);
	check((g) => { g.notMeasured[0].reason = 'toString'; }, /no reason for Not measured/);
	for (const old of ['unscored', 'notRun', 'skipped']) check((g) => { g[old] = [{ name: 'x', reason: 'y' }]; }, new RegExp(`unknown field ${old}`));
	// (a reason to leave the total belongs to one tool)
	check((g) => { g.notApplicable = [{ name: 'x', reason: 'networking' }]; }, /"networking" is a reason of r-object, not of r-engine/);
	const object = { ...sample(), engine: 'r-object' };
	object.categories[0].groups[1].notApplicable = [{ name: 'x', reason: 'networking' }];
	assert.deepEqual(validate(object), []);
	// (a case that has a result is measured, and one that differs never hides behind an old word for a case that isn't)
	check((g) => { g.notMeasured[0].match = 1; }, /has a result, so it is no case under Not measured/);
	for (const note of ['not measured: no take', 'unmeasured', 'untested', 'no case', 'not scored: x', 'pending Studio']) check((g) => { g.failing[0].note = note; }, /is under Differs, but its note says it isn't measured/);
	check((g) => { g.failing[0].reason = 'no-recording'; }, /has a reason, which only a case under Not measured or Doesn't apply gives/);
	assert.throws(() => notMeasured({ name: 'x' }, 'client takes'), /no reason "client takes" for Not measured: choose one from tools\/parity-page\/states\.mjs/);
	assert.throws(() => notApplicable({ name: 'x' }, 'no-recording'), /no reason "no-recording" for Doesn't apply/);
	assert.throws(() => reasonText('differs', 'no-recording'), /no reason/);
	assert.deepEqual(notMeasured({ name: 'x', path: 'p', line: 3, ok: false }, 'no-test', 'why'), { name: 'x', reason: 'no-test', note: 'why', path: 'p', line: 3 });
});

test('a page\'s own sentences use the states\' words alone', () => {
	const check = (change, error) => { const data = sample(); change(data.categories[0], data); assert.match(validate(data).join('\n'), error); };
	check((cat) => { cat.name = 'Unmeasured'; }, /name says "Unmeasured": the states are Matches, Close, Differs, Not measured, Doesn't apply/);
	check((cat) => { cat.match = 'Two are not scored.'; }, /match says "not scored"/);
	check((cat) => { cat.how = ['Fine.', 'A recording is queued.']; }, /how says "queued"/);
	check((cat) => { cat.groups[0].title = 'Pending'; }, /title says "Pending"/);
	// (nor do the reasons themselves; each is a few plain words with no full stop)
	const sentences = [...Object.values(NOT_MEASURED), ...Object.values(NOT_APPLICABLE).map((r) => r.text), ...Object.values(MEANINGS)];
	for (const text of sentences) {
		assert.doesNotMatch(text, OLD_STATES, text);
		assert.match(text, /^[A-Z][^.\n]*[a-z]$/, text);
		assert.doesNotMatch(text, /\b(?:take|takes|client|lit|scored|harness|probe|capture)\b/i, text);
	}
	assert.equal(new Set(sentences).size, sentences.length);
	for (const text of [...Object.values(NOT_MEASURED), ...Object.values(NOT_APPLICABLE).map((r) => r.text)]) assert.ok(text.split(' ').length <= 4, `a reason is four words at most: ${text}`);
	for (const { engine } of Object.values(NOT_APPLICABLE)) assert.ok(ENGINES.some((e) => e.key === engine));
	assert.deepEqual(Object.values(STATES), ['Matches', 'Close', 'Differs', 'Not measured', "Doesn't apply"]);
});

test('the sentence about our own automation tool counts what it recorded', () => {
	assert.match(automationNote(1, 1036, 'scripts'), /^1 of the 1,036 scripts here uses a recording made with our own automation tool\. It injects code /);
	assert.match(automationNote(40, 1036, 'scripts'), /^40 of the 1,036 scripts here use recordings /);
	assert.match(automationNote(1036, 1036, 'scripts'), /^All 1,036 scripts here use recordings /);
});

test('a test or a comment names its reason in brackets, and anything looser stops the collector', () => {
	assert.deepEqual(parseNotMeasured('not measured (no-recording)', 'x'), { reason: 'no-recording' });
	assert.deepEqual(parseNotMeasured('Not measured (not-recordable): an EditableImage has\n  no mip levels', 'x'), { reason: 'not-recordable', note: 'an EditableImage has no mip levels' });
	assert.equal(parseNotMeasured('known failing: 3 differ', 'x'), null);
	assert.equal(parseNotMeasured(undefined, 'x'), null);
	assert.throws(() => parseNotMeasured('not measured: queued', 'a.rs'), /a\.rs: "not measured: queued" must read "not measured \(<reason>\)"/);
	assert.throws(() => parseNotMeasured('not measured (waiting)', 'a.rs'), /must read/);
	assert.ok(hidesState('Not decided: noise') && hidesState("doesn't apply: x") && !hidesState('known failing: nothing measured'));
});

// The three repositories hold the same shared files, by copying. shared.json has their digests and a version, so a change to one of
// them is a change to shared.json, with the next version. Where the other two are checked out beside this one, those at the same
// version must have the same digests; one at another version has the change still to come, or came first.
test('the files the three sites share are the ones shared.json names, the same in each repository', () => {
	const here = dirname(fileURLToPath(import.meta.url));
	const shared = JSON.parse(readFileSync(join(here, 'shared.json'), 'utf8'));
	const digest = (file) => createHash('sha256').update(readFileSync(join(here, file), 'utf8').replace(/\r\n/g, '\n')).digest('hex');
	assert.deepEqual(Object.keys(shared.files), ['FORMAT.md', 'build.mjs', 'installed.mjs', 'page.css', 'page.js', 'render.mjs', 'states.mjs', 'test.mjs']);
	// (r-engine has no case that needs a Roblox install, so no installed.mjs)
	for (const [file, was] of Object.entries(shared.files).filter(([file]) => file !== 'installed.mjs' || existsSync(join(here, file)))) assert.equal(digest(file), was, `${file} changed: raise shared.json's version, put the new digest in it, and copy the shared files to the other two repositories`);
	const git = (cwd, ...args) => { try { return execFileSync('git', ['-C', cwd, ...args], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim(); } catch { return null; } };
	const dir = git(here, 'rev-parse', '--path-format=absolute', '--git-common-dir');
	for (const { repo } of dir ? ENGINES : []) {
		const text = git(resolve(dir, '..', '..', repo), 'show', 'origin/main:tools/parity-page/shared.json');
		const other = text && JSON.parse(text);
		if (other && other.version === shared.version) assert.deepEqual(other.files, shared.files, `${repo} has version ${shared.version} of the shared files with other contents`);
	}
});

test('the engine\'s page: the tabs, its total as its own row, then its categories as linked rows', () => {
	const html = pageAt(renderSite(sample()), '');
	assert.match(html, /<nav class="tabs" aria-label="Engines"><a href=".\/" aria-current="page">r-engine<\/a><a href="..\/r-object\/">r-object<\/a><a href="..\/r-interface\/">r-interface<\/a><\/nav>/);
	assert.match(html, /<a class="site" href=".\/">Parity with Roblox<\/a>/);
	assert.doesNotMatch(html, /class="crumbs"/);
	assert.match(html, /<main>\n<div class="own"><div class="row"><h1 class="name">r-engine<\/h1><span class="bar" aria-hidden="true">.*?<\/span><span class="share">86\.6%<\/span><span class="counts"><span class="n matches" title="The same as Roblox"><span class="state">Matches<\/span> 13<\/span><span class="n close"><\/span><span class="n differs" title="[^"]+"><span class="state">Differs<\/span> 1<\/span>/);
	// (the list's head has the states' words, each with its meaning; every row has its share and a count per state)
	assert.match(html, /<div class="row heads" aria-hidden="true"><span class="n matches" title="The same as Roblox">Matches<\/span><span class="n differs" title="[^"]+">Differs<\/span><span class="n not-measured" title="[^"]+">Not measured<\/span><\/div><ul class="rows">/);
	assert.match(html, /<div class="list" style="--states:3">/);
	assert.match(html, /<a class="row" href="script-api\/"><span class="name">Script API &lt;b&gt;<\/span><span class="bar" aria-hidden="true"><span class="matches" style="flex-grow:13"><\/span><span class="differs" style="flex-grow:1"><\/span><span class="not-measured" style="flex-grow:1"><\/span><\/span><span class="share">86\.6%<\/span><span class="counts"><span class="n matches"><span class="state">Matches<\/span> 13<\/span><span class="n differs"><span class="state">Differs<\/span> 1<\/span><span class="n not-measured"><span class="state">Not measured<\/span> 1<\/span><\/span><\/a>/);
	assert.doesNotMatch(html, /<b>Script/);
	assert.match(html, /<link rel="stylesheet" href=".\/page.css">/);
	assert.match(html, /<footer><a href="https:\/\/github.com\/owner\/r-engine">r-engine<\/a> v1\.2\.3 · <a href="[^"]+\/commit\/0123[^"]+">0123456<\/a> · 3 December 2026<\/footer>/);
	assert.match(pageAt(renderSite({ ...sample(), categories: [] }), ''), /<h1 class="name">r-engine<\/h1><\/div>\n<p>No categories yet<\/p>/);
});

test('a category\'s page: breadcrumb, its own row, its groups and why some cases aren\'t measured, with no sentence', () => {
	const data = sample();
	data.categories[0].groups[0] = { name: 'Signals', title: 'Signals <i>', total: 2, match: 2, failing: [] };
	data.categories[0].groups[1].notMeasured.push({ name: 'a', reason: 'no-test' }, { name: 'b', reason: 'no-test' });
	data.categories[0].groups[1].total = 7;
	const html = pageAt(renderSite(data), 'script-api/');
	assert.match(html, /<ol><li><a href="..\/">r-engine<\/a><\/li><li aria-current="page">Script API &lt;b&gt;<\/li><\/ol>/);
	assert.match(html, /<div class="own"><div class="row"><h1 class="name">Script API &lt;b&gt;<\/h1><span class="bar"/);
	assert.match(html, /<p class="more"><a href="how\/">How it's measured<\/a><\/p>\n<\/main>/);
	assert.doesNotMatch(html, /Exact output|data-prose/);
	// (a group that matches in full goes below the others, in green; its title is shown in place of its name, which its folder keeps)
	assert.match(html, /<ul class="rows"><li><a class="row" href="tweens\/"><span class="name">Tweens<\/span>.*?<\/li><li><a class="row" href="signals\/"><span class="name">Signals &lt;i&gt;<\/span><span class="bar" aria-hidden="true"><span class="matches" style="flex-grow:2"><\/span><\/span><span class="share">100%<\/span>/);
	assert.match(html, /<section><h2>Not measured <span>3<\/span><\/h2><ul class="reasons"><li><span>2<\/span> <span>No test yet<\/span><\/li><li><span>1<\/span> <span>No recording yet<\/span><\/li><\/ul><\/section>/);
	assert.doesNotMatch(html, /Doesn&#39;t apply/);
	assert.match(html, /<link rel="stylesheet" href="..\/page.css">/);
	assert.match(html, /<a href="..\/..\/r-interface\/">r-interface<\/a>/);
});

test('the site\'s total counts a case once that two categories list', () => {
	const data = sample();
	const probe = (name, more = {}) => ({ name, path: 'p/late.luau', ...more });
	data.categories = [
		{ id: 'scripts', name: 'Scripts', match: 'x', groups: [
			{ name: 'Client', total: 2, match: 1, passing: [probe('late')], failing: [{ name: 'only', path: 'p/only.luau' }] },
			{ name: 'Server', total: 1, match: 0, failing: [probe('late', { close: true })] },
		] },
		// (the same script under its folder's name, one of its own, and one whose test has another name; two cases have no name)
		{ id: 'networking', name: 'Networking', match: 'x', groups: [{ name: 'All', total: 6, match: 4, passing: [probe('loopback/late'), probe('late member')], failing: [{ name: 'loopback/only', path: 'p/only.luau' }], notMeasured: [{ name: 'new', reason: 'no-test' }] }] },
	];
	assert.deepEqual(validate(data), []);
	assert.deepEqual(siteTotals(data), { match: 4, close: 1, differ: 1, notMeasured: 1, total: 7, notApplicable: 0 });
	assert.match(pageAt(renderSite(data), ''), /<h1 class="name">r-engine<\/h1>.*?<span class="share">57\.1%<\/span>/);
	// (a category's own row keeps all of its cases)
	assert.deepEqual(totals(data.categories[1]), { match: 4, close: 0, differ: 1, notMeasured: 1, total: 6, notApplicable: 0 });
	assert.deepEqual(siteTotals(rich()), totals(rich().categories[0]));
});

test('a category may say how it is measured, on a page of its own', () => {
	const data = sample();
	const cat = data.categories[0];
	// (a group named How keeps its folder; the page of how it is measured takes the next free one)
	data.categories[0] = { ...cat, match: 'Scenes <b> drawn alike.', roblox: 'Roblox Studio 0.747', how: ['A pixel\'s floor <i>.', 'Second.'], groups: [...cat.groups, { name: 'How', total: 1, match: 1, failing: [] }] };
	assert.deepEqual(validate(data), []);
	const pages = renderSite(data);
	assert.match(pageAt(pages, 'script-api/'), /<p class="more"><a href="how-2\/">How it's measured<\/a><\/p>/);
	assert.ok(pages.some((p) => p.dir === 'script-api/how/'));
	const how = pageAt(pages, 'script-api/how-2/');
	assert.match(how, /<li><a href="..\/">Script API &lt;b&gt;<\/a><\/li><li aria-current="page">How it&#39;s measured<\/li>/);
	assert.match(how, /<h1 class="name">How it&#39;s measured<\/h1><\/div>/);
	assert.match(how, /<p>Scenes &lt;b&gt; drawn alike\.<\/p><p>Compared with Roblox Studio 0\.747\.<\/p><p>A pixel&#39;s floor &lt;i&gt;\.<\/p><p>Second\.<\/p>/);
	// (and every category's page ends with the way of counting)
	assert.ok(how.includes(`<p>${COUNTING.replaceAll("'", '&#39;')}</p></div>`));
	assert.ok(renderSite(sample()).every((p) => !p.dir.endsWith('/how/') || p.html.includes(COUNTING.replaceAll("'", '&#39;'))));
	for (const bad of [[], [''], 'text', [1]]) {
		assert.match(validate({ ...data, categories: [{ ...data.categories[0], how: bad }] }).join('\n'), /bad how/);
	}
	assert.match(validate({ ...data, categories: [{ ...data.categories[0], roblox: '' }] }).join('\n'), /bad roblox/);
});

test('a group\'s page lists the cases that differ, worst first, then the ones not measured, then the matching ones in green', () => {
	const pages = renderSite(rich(), results());
	const html = pageAt(pages, 'script-api/client-and-server/');
	assert.match(html, /<ol><li><a href="..\/..\/">r-engine<\/a><\/li><li><a href="..\/">Script API &lt;b&gt;<\/a><\/li><li aria-current="page">Client and server<\/li><\/ol>/);
	assert.match(html, /<h1 class="name">Client and server<\/h1>/);
	// (one that differs as a whole has no share, so it reads as the worst, with its note folded away below the list; a case with
	// results links to them; each row's anchor is its case's folder name, so a link from elsewhere lands on it)
	assert.match(html, /<section><h2>Differs <span>2<\/span><\/h2><ul class="cases" style="--count:5ch"><li id="broken" title="it stops with an error"><div class="row"><span class="name">broken<\/span><span class="square" role="img" aria-label="Differs"><\/span><\/div><\/li><li id="clips_2"><a class="row" href="clips_2\/"><span class="name">clips_<wbr>2<\/span><span class="bar" aria-hidden="true"><span class="matches" style="flex-grow:2"><\/span><span class="differs" style="flex-grow:2"><\/span><\/span><span class="share">50\.0%<\/span><span class="count">2 \/ 4<\/span><\/a><\/li><\/ul><details /);
	assert.match(html, /<\/ul><details class="why"><summary>Why<\/summary><p><b>broken<\/b> it stops with an error<\/p><\/details><\/section>/);
	// (then the matching ones, with the same N / M width: one with results has its counts and a link, one without a full bar)
	assert.match(html, /<section><h2>Matches <span>2<\/span><\/h2><ul class="cases" style="--count:5ch"><li id="lists"><a class="row" href="lists\/"><span class="name">lists<\/span><span class="bar" aria-hidden="true"><span class="matches" style="flex-grow:2"><\/span><\/span><span class="share">100%<\/span><span class="count">2 \/ 2<\/span><\/a><\/li><li id="zz"><div class="row"><span class="name">zz<\/span><span class="bar" aria-hidden="true"><span class="matches" style="flex-grow:1"><\/span><\/span><span class="share">100%<\/span><span class="count"><\/span><\/div><\/li><\/ul><\/section>/);
	assert.doesNotMatch(html, /Not measured <span>/);
	const tweens = pageAt(pages, 'script-api/tweens/');
	assert.match(tweens, /<section><h2>Not measured <span>1<\/span><\/h2><h3>No recording yet<\/h3><ul class="cases"><li id="late"><div class="row"><span class="name">late<\/span><\/div><\/li><\/ul><\/section>/);
	assert.ok(tweens.indexOf('<h2>Differs') < tweens.indexOf('<h2>Not measured') && tweens.indexOf('<h2>Not measured') < tweens.indexOf('<h2>Matches'));
	// (no names given: one green row that counts them, after any that have one)
	assert.match(pageAt(pages, 'script-api/signals/'), /<h2>Matches <span>10<\/span><\/h2><ul class="cases" style="--count:7ch"><li><div class="row"><span class="name">10 cases<\/span><span class="bar"[^>]*><span class="matches" style="flex-grow:10"><\/span><\/span><span class="share">100%<\/span><span class="count">10 \/ 10<\/span><\/div><\/li><\/ul>/);
	const some = rich();
	some.categories[0].groups[2].total = 5;
	some.categories[0].groups[2].match = 3;
	assert.match(pageAt(renderSite(some, results()), 'script-api/client-and-server/'), /<li id="zz">.*?<\/li><li><div class="row"><span class="name">1 more<\/span>/);
});

test('a failing case with counts is a small bar and its share', () => {
	const data = sample();
	data.categories[0].groups[1] = {
		name: 'Tweens', total: 5, match: 2, failing: [
			{ name: 'clips', path: 'p/clips.luau', match: 219, total: 236 },
			{ name: 'chain', path: 'p/chain.luau', match: 7, total: 142, unit: 'frames' },
			{ name: 'none', match: 0, total: 9 },
		],
	};
	assert.deepEqual(validate(data), []);
	const html = pageAt(renderSite(data), 'script-api/tweens/');
	assert.match(html, /<span class="name">none<\/span><span class="bar" aria-hidden="true"><span class="differs" style="flex-grow:9"><\/span><\/span><span class="share">0%<\/span><span class="count">0 \/ 9<\/span>/);
	assert.match(html, /<div class="row"><span class="name">clips<\/span><span class="bar" aria-hidden="true"><span class="matches" style="flex-grow:219"><\/span><span class="differs" style="flex-grow:17"><\/span><\/span><span class="share">92\.7%<\/span><span class="count">219 \/ 236<\/span><\/div>/);
	assert.ok(html.indexOf('>none<') < html.indexOf('>chain<') && html.indexOf('>chain<') < html.indexOf('>clips<'), 'worst share first');
	for (const [bad, error] of [[{ match: 5, total: 5 }, /case x has bad counts/], [{ match: 1 }, /case x has bad counts/], [{ match: -1, total: 3 }, /case x has bad counts/], [{ match: 1, total: 3, unit: '<b>' }, /case x has a bad unit/]]) {
		const broken = sample();
		broken.categories[0].groups[1].failing = [{ name: 'x', ...bad }];
		assert.match(validate(broken).join('\n'), error);
	}
});

test('a case that isn\'t measured counts in the total and not as a match, under its reason, with a longer explanation where one helps', () => {
	const data = rich();
	const g = data.categories[0].groups[2];
	g.notMeasured = [
		{ name: 'moving <x>', reason: 'recordings-disagree', note: 'the clouds move' },
		{ name: 'later', reason: 'recordings-disagree', note: 'the sun moves', url: 'https://example.com/a?b=1&c' },
		{ name: 'cloudy', reason: 'recordings-disagree', note: 'the clouds move' },
		{ name: 'gone', reason: 'old-source' },
	];
	g.total = 8;
	data.categories[0].groups.push({ name: 'Only these', total: 1, match: 0, failing: [], notMeasured: [{ name: 'a', reason: 'no-test' }] });
	assert.deepEqual(validate(data), []);
	const pages = renderSite(data, results());
	// (15 of 24: the share falls with every case not measured, and each row says how many there are, with an empty cell for none)
	assert.match(pageAt(pages, 'script-api/'), /<a class="row" href="signals\/">.*?<span class="n matches"><span class="state">Matches<\/span> 10<\/span><span class="n differs"><\/span><span class="n not-measured"><\/span><\/span><\/a>/);
	assert.match(pageAt(pages, ''), /<span class="share">62\.5%<\/span><span class="counts"><span class="n matches"><span class="state">Matches<\/span> 15<\/span><span class="n differs"><span class="state">Differs<\/span> 3<\/span><span class="n not-measured"><span class="state">Not measured<\/span> 6<\/span><\/span>/);
	const cat = pageAt(pages, 'script-api/');
	assert.match(cat, /<a class="row" href="only-these\/"><span class="name">Only these<\/span><span class="bar" aria-hidden="true"><span class="not-measured" style="flex-grow:1"><\/span><\/span><span class="share">0%<\/span>/);
	// (its page has them under their reasons, the most common first; an explanation several share is given once)
	const html = pageAt(pages, 'script-api/client-and-server/');
	assert.match(html, /<h2>Not measured <span>4<\/span><\/h2><h3>Recordings disagree <span>3<\/span><\/h3><ul class="cases"><li id="moving-x" title="the clouds move">.*?<li id="later" title="the sun moves"><div class="row"><span class="name"><a href="https:\/\/example\.com\/a\?b=1&amp;c">later<\/a><\/span><\/div><\/li>.*?<h3>Recording no longer accepted <span>1<\/span><\/h3>/);
	assert.match(html, /<details class="why"><summary>Why<\/summary><p><b>moving &lt;x&gt;, cloudy<\/b> the clouds move<\/p><p><b>later<\/b> the sun moves<\/p><\/details><\/section>/);
	// (one that many share says how many)
	g.notMeasured.push(...['p', 'q'].map((name) => ({ name, reason: 'no-test', note: 'the clouds move' })));
	g.total += 2;
	assert.match(pageAt(renderSite(data), 'script-api/client-and-server/'), /<p><b>4 cases<\/b> the clouds move<\/p>/);
	assert.equal(caseAnchors(g).get(g.notMeasured[0]), 'moving-x');
});

test('a close case has a yellow part, a column and a list of its own, and never raises the share', () => {
	const data = rich();
	const before = pageAt(renderSite(data), '');
	assert.doesNotMatch(before, />Close</);
	const g = data.categories[0].groups[2];
	const near = g.failing.find((c) => c.name === 'clips_2');
	near.close = true;
	assert.deepEqual(validate(data), []);
	assert.deepEqual(totals(data.categories[0]), { match: 15, close: 1, differ: 2, notMeasured: 1, total: 19, notApplicable: 0 });
	const pages = renderSite(data, results());
	const html = pageAt(pages, '');
	assert.match(html, /<div class="list" style="--states:4">/);
	assert.match(html, /<span class="n matches" [^>]+>Matches<\/span><span class="n close" title="Not exact, but hard to tell from Roblox by eye">Close<\/span><span class="n differs"/);
	assert.match(html, /<span class="matches" style="flex-grow:15"><\/span><span class="close" style="flex-grow:1"><\/span><span class="differs" style="flex-grow:2"><\/span>/);
	const share = (page) => /<span class="share">([^<]+)</.exec(page)[1];
	assert.equal(share(html), share(before));
	// (after the ones that differ and before the ones that match, what it misses yellow, on its own page too)
	const group = pageAt(pages, 'script-api/client-and-server/');
	assert.match(group, /<h2>Differs <span>1<\/span><\/h2>.*<h2>Close <span>1<\/span><\/h2><ul class="cases"[^>]*><li id="clips_2">.*?<span class="close" style="flex-grow:2"><\/span>.*<h2>Matches/s);
	const own = pageAt(pages, 'script-api/client-and-server/clips_2/');
	assert.match(own, /<span class="matches" style="flex-grow:2"><\/span><span class="close" style="flex-grow:2"><\/span>/);
	assert.match(own, /<div class="results close"/);
	const svg = renderSummarySvg(data);
	assert.match(svg, /■<\/tspan> Close<\/text>/);
	assert.ok(svg.includes(`fill="${STATE_COLORS.close}"`));
	assert.doesNotMatch(renderSummarySvg(rich()), /Close/);
	// (only a case that differs is close, and only as true)
	near.close = 1;
	assert.match(validate(data).join('\n'), /clips_2 has a bad close/);
	delete near.close;
	g.passing[0].close = true;
	assert.match(validate(data).join('\n'), /has a bad close, which only a case that differs may have/);
});

test('a case that doesn\'t apply is outside the total and folded away, and a group of nothing else has no row and no page', () => {
	const data = { ...rich(), engine: 'r-object' };
	const g = data.categories[0].groups[2];
	g.notApplicable = [{ name: 'replicates', reason: 'networking' }];
	data.categories[0].groups.push({ name: 'None of ours', total: 0, match: 0, failing: [], notApplicable: [{ name: 'a', reason: 'physics' }, { name: 'b', reason: 'physics' }] });
	assert.deepEqual(validate(data), []);
	assert.deepEqual(totals(data.categories[0]), { match: 15, close: 0, differ: 3, notMeasured: 1, total: 19, notApplicable: 3 });
	const pages = renderSite(data);
	assert.match(pageAt(pages, ''), /<span class="share">78\.9%<\/span>/);
	const cat = pageAt(pages, 'script-api/');
	assert.match(cat, /<details class="apart"><summary>Doesn&#39;t apply <span>3<\/span><\/summary><ul class="reasons"><li><span>2<\/span> <span>Physics<\/span><\/li><li><span>1<\/span> <span>Networking<\/span><\/li><\/ul><\/details>/);
	assert.doesNotMatch(cat, /none-of-ours|None of ours/);
	assert.ok(!pages.some((p) => p.dir.includes('none-of-ours')));
	const html = pageAt(pages, 'script-api/client-and-server/');
	assert.match(html, /<h2>Matches.*<\/section><details class="apart"><summary>Doesn&#39;t apply <span>1<\/span><\/summary><h3>Networking<\/h3><ul class="cases"><li id="replicates">/s);
	// (a category has to count something)
	const none = { ...sample(), engine: 'r-object' };
	none.categories[0].groups = [data.categories[0].groups.at(-1)];
	assert.match(validate(none).join('\n'), /category script-api: no case counts in its total/);
});

test('how a category is measured says how many of its cases were checked on our own PC, and when', () => {
	const data = rich();
	const run = { studio: '0.751.0.1', date: '2026-12-19', commit: 'fedcba9876543210fedcba9876543210fedcba98' };
	const g = data.categories[0].groups[2];
	g.passing[1].installed = run;
	g.failing[1].installed = { ...run, date: '2026-12-21' };
	assert.deepEqual(validate(data), []);
	const pages = renderSite(data, results());
	for (const dir of ['', 'script-api/', 'script-api/client-and-server/']) assert.doesNotMatch(pageAt(pages, dir), /our PC|our own PC/);
	assert.match(pageAt(pages, 'script-api/how/'), /<p>2 cases were checked on our own PC with Roblox Studio, from 19 December 2026 to 21 December 2026\.<\/p>/);
	for (const c of [...g.passing, ...g.failing]) c.installed = run;
	assert.match(pageAt(renderSite(data), 'script-api/how/'), /<p>4 cases were checked on our own PC with Roblox Studio, on 19 December 2026\.<\/p>/);
	g.failing[1].installed = { date: '2026-12-19' };
	assert.match(validate(data).join('\n'), /case broken does not name the run on our own PC it is from/);
});

test('a case\'s page: a square per result, then Roblox\'s line beside r-engine\'s for each that differs, and its source', () => {
	const pages = renderSite(rich(), results());
	assert.deepEqual(pages.map((p) => p.dir).filter((dir) => dir.split('/').length > 3), ['script-api/client-and-server/clips_2/', 'script-api/client-and-server/lists/']);
	const html = pageAt(pages, 'script-api/client-and-server/clips_2/');
	assert.match(html, /<ol><li><a href="..\/..\/..\/">r-engine<\/a><\/li><li><a href="..\/..\/">Script API &lt;b&gt;<\/a><\/li><li><a href="..\/">Client and server<\/a><\/li><li aria-current="page">clips_<wbr>2<\/li><\/ol>/);
	assert.match(html, /<h1 class="name">clips_<wbr>2<\/h1><span class="bar" aria-hidden="true"><span class="matches" style="flex-grow:2"><\/span><span class="differs" style="flex-grow:2"><\/span><\/span><span class="share">50\.0%<\/span><span class="count">2 \/ 4<\/span>/);
	assert.match(html, /<div class="results" aria-hidden="true"><i title="a 1"><\/i><a href="#r2" title="Length 1\.2333333" tabindex="-1"><\/a><i title="c"><\/i><a href="#r4" title="d &lt;x&gt;" tabindex="-1"><\/a><\/div>/);
	assert.match(html, /<table class="pairs"><thead><tr><th>Roblox<\/th><th>r-engine<\/th><\/tr><\/thead><tbody>/);
	assert.match(html, /<tr id="r2"><td data-side="Roblox">Length <mark>1\.2333333<\/mark><\/td><td data-side="r-engine">Length <mark>1\.2333334<\/mark><\/td><\/tr>/);
	assert.match(html, /<tr id="r4"><td data-side="Roblox">d &lt;x&gt;<\/td><td data-side="r-engine"><\/td><\/tr><\/tbody><\/table>/);
	assert.match(html, /<p class="source"><a href="https:\/\/github.com\/owner\/r-engine\/blob\/0123456789abcdef0123456789abcdef01234567\/p\/clips_2\.luau">p\/clips_2\.luau<\/a><\/p>/);
	assert.match(html, /<link rel="stylesheet" href="..\/..\/..\/page.css">/);
	assert.match(html, /<script type="module" src="..\/..\/..\/page.js"><\/script>/);
	assert.match(html, /<a href="..\/..\/..\/..\/r-object\/">r-object<\/a>/);
	// (a case where every result matches: green squares and no rows)
	const lists = pageAt(pages, 'script-api/client-and-server/lists/');
	assert.match(lists, /<div class="results" aria-hidden="true"><i title="x"><\/i><i title="y"><\/i><\/div><p class="source">/);
	assert.match(lists, /<span class="bar" aria-hidden="true"><span class="matches" style="flex-grow:2"><\/span><\/span>/);
	assert.doesNotMatch(lists, /<table/);
});

test('a result that differs links to its causes, on this site or a sibling\'s', () => {
	const r = results();
	const clips = r.categories['script-api']['Client and server'].clips_2;
	clips.differ[0].push([{ site: 'r-engine', href: 'script-api/tweens/#tween-x', label: 'r-engine › Script API › Tweens › tween "x"' }]);
	clips.differ[1].push([{ site: 'r-object', href: 'rendering/', label: 'r-object › Rendering' }, { site: 'r-interface', href: 'navigation/d-pad-presses/', label: 'r-interface › D-pad <b>' }]);
	assert.deepEqual(validateResults(rich(), r), []);
	const html = pageAt(renderSite(rich(), r), 'script-api/client-and-server/clips_2/');
	assert.match(html, /<tr id="r2"><td data-side="Roblox">Length <mark>1\.2333333<\/mark><\/td><td data-side="r-engine">Length <mark>1\.2333334<\/mark><\/td><\/tr><tr class="cause"><td colspan="2">Cause: <a href="..\/..\/..\/script-api\/tweens\/#tween-x">r-engine › Script API › Tweens › tween &quot;x&quot;<\/a><\/td><\/tr>/);
	assert.match(html, /<tr class="cause"><td colspan="2">Causes: <a href="..\/..\/..\/..\/r-object\/rendering\/">r-object › Rendering<\/a>, <a href="..\/..\/..\/..\/r-interface\/navigation\/d-pad-presses\/">r-interface › D-pad &lt;b&gt;<\/a><\/td><\/tr><\/tbody>/);
	// (the anchor a cause names is the case's row on its group's page)
	assert.match(pageAt(renderSite(rich(), r), 'script-api/tweens/'), /<li id="tween-x">/);
	for (const bad of [[], [{ site: 'xyz', href: 'a/', label: 'x' }], [{ site: 'r-engine', href: 'https://example.com/', label: 'x' }], [{ site: 'r-engine', href: '../a/', label: 'x' }], [{ site: 'r-engine', href: 'a/', label: '' }], 'a/']) {
		const broken = results();
		broken.categories['script-api']['Client and server'].clips_2.differ[0].push(bad);
		assert.match(validateResults(rich(), broken).join('\n'), /clips_2: bad causes/, JSON.stringify(bad));
	}
	const four = results();
	four.categories['script-api']['Client and server'].clips_2.differ[0].push([], 'x');
	assert.match(validateResults(rich(), four).join('\n'), /bad differing results/);
});

test('the words where two lines differ are marked, whole numbers and each place apart', () => {
	assert.deepEqual(marked('Size 1.25 2', 'Size 1.5 2'), ['Size <mark>1.25</mark> 2', 'Size <mark>1.5</mark> 2']);
	assert.deepEqual(marked('A@later, B@later', 'A@1, B@1'), ['A@<mark>later</mark>, B@<mark>later</mark>', 'A@<mark>1</mark>, B@<mark>1</mark>']);
	assert.deepEqual(marked('a b c', 'a c'), ['a <mark>b </mark>c', 'a c']);
	assert.deepEqual(marked('state x y end', 'state p q end'), ['state <mark>x y</mark> end', 'state <mark>p q</mark> end']);
	assert.deepEqual(marked('C=-0.5', 'C=-0.8'), ['C=<mark>-0.5</mark>', 'C=<mark>-0.8</mark>']);
	assert.deepEqual(marked('one', 'two'), ['one', 'two']);
	assert.deepEqual(marked('x <y>', null), ['x &lt;y&gt;', '']);
	assert.deepEqual(marked('same <b>', 'same <b>'), ['same &lt;b&gt;', 'same &lt;b&gt;']);
});

test('results must go with the data: its commit, its cases and their counts', () => {
	assert.deepEqual(validateResults(rich(), results()), []);
	const check = (change, error) => {
		const r = results();
		change(r);
		assert.match(validateResults(rich(), r).join('\n'), error);
	};
	const cases = (r) => r.categories['script-api']['Client and server'];
	check((r) => { r.commit = 'f'.repeat(40); }, /measured at f+, the data at 0123/);
	check((r) => { r.engine = 'r-interface'; }, /engine is r-interface/);
	check((r) => { cases(r).clips_2.differ.pop(); }, /3 \/ 4 results, but the case counts 2 \/ 4/);
	check((r) => { cases(r).clips_2.differ = [[3, null], [1, 'x']]; }, /bad differing results/);
	check((r) => { cases(r).clips_2.differ = [[1, 'x'], [4, null]]; }, /bad differing results/);
	check((r) => { cases(r).clips_2.lines = [1, 2, 3, 4]; }, /lines is not a list of lines/);
	check((r) => { cases(r).nope = { lines: [], differ: [] }; }, /nope: no such case/);
	check((r) => { cases(r).broken = { lines: ['a'], differ: [[0, null]] }; }, /broken: the case has results but no counts/);
	check((r) => { cases(r).lists.differ = [[0, 'z']]; }, /a matching case has differing results/);
	check((r) => { r.categories.physics = {}; }, /no category physics/);
	check((r) => { r.categories['script-api'].Nope = {}; }, /no group Nope/);
});

// The sample's results with frames on two cases: three on the one that differs, one on the matching one
const framed = () => {
	const r = results();
	const cases = r.categories['script-api']['Client and server'];
	cases.clips_2.frames = [
		{ src: 'client-and-server/clips_2.client.webp', width: 320, height: 180, caption: 'Roblox client' },
		{ src: 'client-and-server/clips_2.r-engine.webp', width: 320, height: 180, caption: 'r-engine <b>' },
		{ src: 'client-and-server/clips_2.diff.webp', width: 320, height: 180, caption: 'Difference' },
	];
	cases.lists.frames = [{ src: 'client-and-server/lists.webp', width: 640, height: 360, caption: 'Roblox client' }];
	return r;
};

test('a case\'s frames follow its lines, each at its own pixel size and named above it', () => {
	const pages = renderSite(rich(), framed());
	const html = pageAt(pages, 'script-api/client-and-server/clips_2/');
	assert.match(html, /<\/table><div class="frames"><figure><figcaption aria-hidden="true">Roblox client<\/figcaption><img src="..\/..\/..\/frames\/client-and-server\/clips_2\.client\.webp" width="320" height="180" alt="Roblox client" loading="lazy" decoding="async"><\/figure>/);
	assert.match(html, /<figcaption aria-hidden="true">r-engine &lt;b&gt;<\/figcaption><img [^>]*alt="r-engine &lt;b&gt;"/);
	assert.match(html, /<\/figure><\/div><p class="source">/);
	assert.match(pageAt(pages, 'script-api/client-and-server/lists/'), /<\/div><div class="frames"><figure><figcaption aria-hidden="true">Roblox client<\/figcaption><img src="..\/..\/..\/frames\/client-and-server\/lists\.webp" width="640" height="360"/);
	// (results without frames draw none)
	assert.doesNotMatch(pageAt(renderSite(rich(), results()), 'script-api/client-and-server/clips_2/'), /class="frames"/);
});

test('a frame names a file inside the frames folder, its pixel size and a caption', () => {
	assert.deepEqual(validateResults(rich(), framed()), []);
	const check = (change, error) => {
		const r = framed();
		change(r.categories['script-api']['Client and server'].clips_2.frames);
		assert.match(validateResults(rich(), r).join('\n'), error);
	};
	for (const src of ['../x.webp', 'a/../x.webp', '/x.webp', 'a//x.webp', '.x.webp', 'C:/x.webp', 'x.svg', 'a b.webp', 'https://x/y.png']) {
		check((frames) => { frames[0].src = src; }, /a frame has a bad src/);
	}
	check((frames) => { frames[1].width = 0; }, /clips_2\.r-engine\.webp has a bad size/);
	check((frames) => { frames[1].height = 1.5; }, /has a bad size/);
	check((frames) => { delete frames[2].caption; }, /clips_2\.diff\.webp has no caption/);
	check((frames) => { frames.length = 0; }, /frames is not a list of frames/);
});

test('build copies the frames the results show, and refuses results whose frames it cannot find', async () => {
	const dir = mkdtempSync(join(tmpdir(), 'parity-page-'));
	try {
		writeFileSync(join(dir, 'in.json'), JSON.stringify(rich()));
		writeFileSync(join(dir, 'results.json'), JSON.stringify(framed()));
		const frames = join(dir, 'frames');
		mkdirSync(join(frames, 'client-and-server'), { recursive: true });
		for (const name of ['clips_2.client', 'clips_2.r-engine', 'clips_2.diff', 'lists', 'unused']) writeFileSync(join(frames, 'client-and-server', `${name}.webp`), name);
		await assert.rejects(build({ data: join(dir, 'in.json'), out: join(dir, 'none'), results: join(dir, 'results.json') }), /show 4 frames: name their folder with --frames/);
		await build({ data: join(dir, 'in.json'), out: join(dir, 'site'), results: join(dir, 'results.json'), frames });
		assert.equal(readFileSync(join(dir, 'site', 'frames', 'client-and-server', 'clips_2.r-engine.webp'), 'utf8'), 'clips_2.r-engine');
		assert.ok(!existsSync(join(dir, 'site', 'frames', 'client-and-server', 'unused.webp')));
		rmSync(join(frames, 'client-and-server', 'lists.webp'));
		await assert.rejects(build({ data: join(dir, 'in.json'), out: join(dir, 'site2'), results: join(dir, 'results.json'), frames }), /1 frames are not in .*client-and-server\/lists\.webp/);
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});

test('folders are slugs, unique among siblings', () => {
	assert.equal(slug('Client and server'), 'client-and-server');
	assert.equal(slug('client/pile-0001'), 'client-pile-0001');
	assert.equal(slug('animation_clips'), 'animation_clips');
	assert.equal(slug('<>'), 'x');
	assert.deepEqual(slugs(['a b', 'a-b', 'A B', 'c']), ['a-b', 'a-b-2', 'a-b-3', 'c']);
	const data = sample();
	data.categories[0].groups = [{ name: 'a b', total: 1, match: 1, failing: [] }, { name: 'a-b', total: 1, match: 1, failing: [] }];
	assert.deepEqual(renderSite(data).map((p) => p.dir), ['', 'script-api/', 'script-api/how/', 'script-api/a-b/', 'script-api/a-b-2/']);
});

test('the README picture shows each category with its share and its cases by state, in both themes', () => {
	const data = sample();
	data.categories.push({ id: 'whole', name: 'Whole', match: 'x', groups: [{ name: 'All', total: 1000, match: 999, failing: [{ name: 'x' }] }] });
	assert.deepEqual(validate(data), []);
	const light = renderSummarySvg(data, 'light');
	assert.match(light, /^<svg xmlns="http:\/\/www\.w3\.org\/2000\/svg" width="720" height="\d+"/);
	assert.match(light, /Script API &lt;b&gt;/);
	assert.doesNotMatch(light, /<b>/);
	for (const word of ['Matches', 'Differs', 'Not measured']) assert.match(light, new RegExp(`■</tspan> ${word}</text>`));
	assert.match(light, /class="f b">86\.6%<\/text><text [^>]+>13<\/text><text [^>]+>1<\/text><text [^>]+>1<\/text>/);
	assert.match(light, /v1\.2\.3, 3 December 2026/);
	assert.match(light, /<title id="title">Parity with Roblox: Script API &lt;b&gt; 86\.6% \(Matches 13, Differs 1, Not measured 1\); Whole 99\.9% \(Matches 999, Differs 1, Not measured 0\)<\/title>/);
	// (a bar's parts fill it, with a gap of 2 between them, and the smallest is still 4 wide)
	const parts = light.split('\n').find((line) => line.includes('>Whole<')).match(/<rect [^>]+>/g).map((r) => ({ x: Number(/ x="([\d.]+)"/.exec(r)[1]), width: Number(/ width="([\d.]+)"/.exec(r)[1]), fill: /fill="([^"]+)"/.exec(r)[1] }));
	assert.deepEqual(parts, [{ x: 0, width: 714, fill: STATE_COLORS.matches }, { x: 716, width: 4, fill: STATE_COLORS.differs }]);
	const dark = renderSummarySvg(data, 'dark');
	assert.match(dark, /fill:#e6edf3/);
	assert.doesNotMatch(dark, /fill:#1f2328/);
	assert.match(renderSummarySvg({ ...sample(), categories: [] }), /No categories yet\./);
	assert.throws(() => renderSummarySvg(sample(), 'sepia'), /no theme sepia/);
});

test('build writes a page per level and the results, and refuses invalid data or results', async () => {
	const dir = mkdtempSync(join(tmpdir(), 'parity-page-'));
	try {
		writeFileSync(join(dir, 'in.json'), JSON.stringify(rich()));
		writeFileSync(join(dir, 'results.json'), JSON.stringify(results()));
		await build({ data: join(dir, 'in.json'), out: join(dir, 'site'), results: join(dir, 'results.json') });
		const site = (...parts) => join(dir, 'site', ...parts);
		for (const page of ['', 'script-api', 'script-api/signals', 'script-api/client-and-server', 'script-api/client-and-server/clips_2']) assert.ok(existsSync(site(page, 'index.html')), page);
		assert.equal(JSON.parse(readFileSync(site('parity.json'), 'utf8')).commit, SHA);
		assert.deepEqual(JSON.parse(gunzipSync(readFileSync(site('results.json.gz')))), results());
		assert.match(readFileSync(site('summary.svg'), 'utf8'), /fill:#1f2328/);
		assert.match(readFileSync(site('summary-dark.svg'), 'utf8'), /fill:#e6edf3/);
		assert.ok(existsSync(site('page.css')) && existsSync(site('page.js')) && existsSync(site('.nojekyll')));
		// (a later build redraws the same pages from what this one published)
		await build({ data: site('parity.json'), out: join(dir, 'again'), results: site('results.json.gz') });
		const clips = 'script-api/client-and-server/clips_2/index.html';
		assert.equal(readFileSync(join(dir, 'again', clips), 'utf8'), readFileSync(site(clips), 'utf8'));
		// (without results: no results pages, and no case row links to one)
		await build({ data: join(dir, 'in.json'), out: join(dir, 'bare') });
		assert.ok(!existsSync(join(dir, 'bare', 'script-api', 'client-and-server', 'clips_2')) && !existsSync(join(dir, 'bare', 'results.json.gz')));
		assert.doesNotMatch(readFileSync(join(dir, 'bare', 'script-api', 'client-and-server', 'index.html'), 'utf8'), /href="clips_2\/"/);
		writeFileSync(join(dir, 'bad.json'), JSON.stringify({ ...sample(), categories: 'x' }));
		await assert.rejects(build({ data: join(dir, 'bad.json'), out: join(dir, 'site2') }), /not valid parity data/);
		writeFileSync(join(dir, 'stale.json.gz'), gzipSync(JSON.stringify({ ...results(), commit: 'f'.repeat(40) })));
		await assert.rejects(build({ data: join(dir, 'in.json'), out: join(dir, 'site3'), results: join(dir, 'stale.json.gz') }), /does not go with/);
		assert.ok(!existsSync(join(dir, 'site3')));
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});
