// Renders one engine's parity site from its parity.json and, when its cases have them, their results (schema 2,
// FORMAT.md here). build.mjs writes the pages; each level is a page of its own: the engine's categories, a category's
// groups, a group's cases and a case's results. Every page reads without scripts. Every string that comes from data
// goes through esc(). A case is in one of the states of states.mjs.
import { COUNTING, MEANINGS, NOT_APPLICABLE, NOT_MEASURED, OLD_STATES, STATES, hidesState, reasonText } from './states.mjs';

export const SCHEMA = 2;

// The three engines, in the order of the tabs at the top of each page.
export const ENGINES = [
	{ key: 'r-engine', repo: 'r-engine', title: 'Engine emulator' },
	{ key: 'r-object', repo: 'r-object', title: 'Object renderer' },
	{ key: 'r-interface', repo: 'r-interface', title: 'UI renderer' },
];

export function esc(value) {
	return String(value ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
}

const isCount = (n) => Number.isInteger(n) && n >= 0;
const isMap = (value) => !!value && typeof value === 'object' && !Array.isArray(value);
const own = (map, key) => (isMap(map) && Object.hasOwn(map, key) ? map[key] : undefined);

const GROUP_FIELDS = ['name', 'title', 'total', 'match', 'failing', 'passing', 'notMeasured', 'notApplicable'];

// Checks a parity.json and returns the problems found (an empty list when it is valid). build.mjs refuses to publish
// data with problems.
export function validate(data) {
	const problems = [];
	if (!data || typeof data !== 'object') return ['not an object'];
	if (data.schema !== SCHEMA) problems.push(`schema is ${data.schema}, expected ${SCHEMA}`);
	if (!ENGINES.some((e) => e.key === data.engine)) problems.push(`unknown engine ${data.engine}`);
	for (const field of ['repo', 'commit', 'measured']) if (typeof data[field] !== 'string' || !data[field]) problems.push(`missing ${field}`);
	if (!Array.isArray(data.categories)) return [...problems, 'categories is not a list'];
	const ids = new Set();
	for (const cat of data.categories) {
		const where = `category ${cat?.id}`;
		if (!cat || typeof cat.id !== 'string' || !/^[a-z0-9-]+$/.test(cat.id)) { problems.push(`bad category id ${cat?.id}`); continue; }
		if (ids.has(cat.id)) problems.push(`${where} appears twice`);
		ids.add(cat.id);
		for (const field of ['name', 'match']) if (typeof cat[field] !== 'string' || !cat[field]) problems.push(`${where}: missing ${field}`);
		problems.push(...sentenceProblems(cat, ['name', 'match', 'roblox'], where));
		if (cat.how !== undefined && (!Array.isArray(cat.how) || !cat.how.length || cat.how.some((p) => typeof p !== 'string' || !p))) problems.push(`${where}: bad how`);
		else for (const p of cat.how ?? []) problems.push(...sentenceProblems({ how: p }, ['how'], where));
		if (!Array.isArray(cat.groups) || cat.groups.length === 0) { problems.push(`${where}: no groups`); continue; }
		if (!cat.groups.some((g) => g?.total > 0)) problems.push(`${where}: no case counts in its total`);
		for (const g of cat.groups) {
			if (!g || typeof g.name !== 'string') { problems.push(`${where}: a group has no name`); continue; }
			problems.push(...groupProblems(g, data.engine, `${where}, group ${g.name}`));
		}
	}
	return problems;
}

// A page's own sentences (not a case's name or note) never use a word an older page had for a state
function sentenceProblems(item, fields, at) {
	return fields.filter((field) => item[field] !== undefined).flatMap((field) => {
		const text = item[field];
		if (typeof text !== 'string' || !text) return [`${at}: bad ${field}`];
		const old = OLD_STATES.exec(text);
		return old ? [`${at}: ${field} says "${old[0]}": the states are ${Object.values(STATES).join(', ')}`] : [];
	});
}

// A group: its matches, the cases that differ and the cases not measured are its total, every one of the last two by name,
// and each case is in one state. A case not measured or outside the total has a reason from states.mjs, one its engine may
// give; a case that differs says so, never that it isn't measured.
function groupProblems(g, engine, at) {
	const problems = Object.keys(g).filter((key) => !GROUP_FIELDS.includes(key)).map((key) => `${at}: unknown field ${key}`);
	problems.push(...sentenceProblems(g, ['title'], at));
	if (!isCount(g.total) || !isCount(g.match) || g.match > g.total) problems.push(`${at}: bad counts ${g.match} / ${g.total}`);
	if (!Array.isArray(g.failing)) return [...problems, `${at}: failing is not a list`];
	// (the matching cases' names, when the tests give them)
	if (g.passing !== undefined && !Array.isArray(g.passing)) return [...problems, `${at}: passing is not a list`];
	for (const field of ['notMeasured', 'notApplicable']) {
		if (g[field] !== undefined && !Array.isArray(g[field])) return [...problems, `${at}: ${field} is not a list of cases`];
	}
	const away = g.notMeasured ?? [];
	if (g.match + g.failing.length + away.length !== g.total) problems.push(`${at}: ${g.match} matches, ${g.failing.length} that differ and ${away.length} not measured are not its total of ${g.total}`);
	if ((g.passing ?? []).length > g.match) problems.push(`${at}: more matching cases listed than counted`);
	const stateOf = new Map();
	for (const [state, cases] of [['matches', g.passing ?? []], ['differs', g.failing], ['notMeasured', away], ['notApplicable', g.notApplicable ?? []]]) {
		for (const c of cases) {
			if (!c || typeof c.name !== 'string' || !c.name) { problems.push(`${at}: a case under ${STATES[state]} has no name`); continue; }
			if ((stateOf.get(c.name) ?? state) !== state) problems.push(`${at}: case ${c.name} is under both ${STATES[stateOf.get(c.name)]} and ${STATES[state]}`);
			stateOf.set(c.name, state);
			problems.push(...caseProblems(c, state, engine, `${at}: case ${c.name}`));
		}
	}
	return problems;
}

function caseProblems(c, state, engine, at) {
	const problems = [];
	if (c.path !== undefined && typeof c.path !== 'string') problems.push(`${at} has a bad path`);
	if (c.url !== undefined && !/^https:\/\/\S+$/.test(c.url)) problems.push(`${at} has a bad url`);
	if (c.note !== undefined && (typeof c.note !== 'string' || !c.note)) problems.push(`${at} has a bad note`);
	if (state === 'notMeasured' || state === 'notApplicable') {
		const list = state === 'notMeasured' ? NOT_MEASURED : NOT_APPLICABLE;
		if (typeof c.reason !== 'string' || !Object.hasOwn(list, c.reason)) problems.push(`${at} gives "${c.reason}", which is no reason for ${STATES[state]} (states.mjs)`);
		else if (state === 'notApplicable' && list[c.reason].engine !== engine) problems.push(`${at}: "${c.reason}" is a reason of ${list[c.reason].engine}, not of ${engine}`);
		if (c.installed !== undefined || c.match !== undefined || c.total !== undefined) problems.push(`${at} has a result, so it is no case under ${STATES[state]}`);
		return problems;
	}
	if (c.reason !== undefined) problems.push(`${at} has a reason, which only a case under ${STATES.notMeasured} or ${STATES.notApplicable} gives`);
	if (typeof c.note === 'string' && hidesState(c.note)) problems.push(`${at} is under ${STATES[state]}, but its note says it isn't measured: "${c.note.slice(0, 60)}"`);
	if (c.close !== undefined && (state !== 'differs' || c.close !== true)) problems.push(`${at} has a bad close, which only a case that differs may have, as true`);
	// (a case made of several results or frames may give their counts, and then it is drawn as a small bar)
	if (state === 'differs' && (c.total !== undefined || c.match !== undefined) && !(isCount(c.total) && isCount(c.match) && c.match < c.total)) problems.push(`${at} has bad counts ${c.match} / ${c.total}`);
	if (c.unit !== undefined && (typeof c.unit !== 'string' || !/^[a-z ]+$/.test(c.unit))) problems.push(`${at} has a bad unit`);
	// (a case the public run could not check, scored on our own PC, names that run)
	if (c.installed !== undefined && !(isMap(c.installed) && ['studio', 'date', 'commit'].every((k) => typeof c.installed[k] === 'string' && c.installed[k]))) problems.push(`${at} does not name the run on our own PC it is from`);
	return problems;
}

// A result that differs may name its causes: failing cases on one of the three sites, each { site, href, label }, href
// a folder of that site (a category, a group or a case page) with an optional #case anchor on a group's page.
const CAUSE_HREF = /^[a-z0-9-]+\/(?:[a-z0-9_-]+\/){0,2}(?:#[a-z0-9_-]+)?$/;
const isCause = (c) => isMap(c) && ENGINES.some((e) => e.key === c.site) && typeof c.href === 'string' && CAUSE_HREF.test(c.href) && typeof c.label === 'string' && c.label !== '';

// Checks a results file against the parity.json it goes with and returns the problems found. Each case's results are
// its lines in order (`lines`) and the ones that differ from Roblox's (`differ`: [index, the engine's line or null],
// and a third item, the causes, when they are known), and they must add up to the case's counts in the data.
export function validateResults(data, results) {
	const problems = [];
	if (!isMap(results)) return ['results: not an object'];
	if (results.schema !== SCHEMA) problems.push(`results: schema is ${results.schema}, expected ${SCHEMA}`);
	if (results.engine !== data.engine) problems.push(`results: engine is ${results.engine}, the data's ${data.engine}`);
	if (results.commit !== data.commit) problems.push(`results: measured at ${results.commit}, the data at ${data.commit}`);
	if (!isMap(results.categories)) return [...problems, 'results: categories is not an object'];
	for (const [id, groups] of Object.entries(results.categories)) {
		const cat = data.categories.find((c) => c.id === id);
		if (!cat || !isMap(groups)) { problems.push(`results: no category ${id}`); continue; }
		for (const [name, cases] of Object.entries(groups)) {
			const g = cat.groups.find((x) => x.name === name);
			if (!g || !isMap(cases)) { problems.push(`results: no group ${name} in ${id}`); continue; }
			for (const [caseName, r] of Object.entries(cases)) {
				const where = `results for ${id} / ${name} / ${caseName}`;
				const failing = g.failing.filter((f) => f.name === caseName);
				const found = failing.length + (g.passing ?? []).filter((p) => p.name === caseName).length;
				if (found !== 1) { problems.push(`${where}: ${found ? 'two cases have that name' : 'no such case'}`); continue; }
				if (!isMap(r) || !Array.isArray(r.lines) || !r.lines.every((line) => typeof line === 'string')) { problems.push(`${where}: lines is not a list of lines`); continue; }
				problems.push(...frameProblems(r.frames, where));
				let last = -1;
				const ok = Array.isArray(r.differ) && r.differ.every((d) => {
					const fine = Array.isArray(d) && (d.length === 2 || d.length === 3) && Number.isInteger(d[0]) && d[0] > last && d[0] < r.lines.length && (d[1] === null || typeof d[1] === 'string');
					if (fine) last = d[0];
					return fine;
				});
				if (!ok) { problems.push(`${where}: bad differing results`); continue; }
				if (!r.differ.every((d) => d.length === 2 || (Array.isArray(d[2]) && d[2].length > 0 && d[2].every(isCause)))) { problems.push(`${where}: bad causes`); continue; }
				const match = r.lines.length - r.differ.length;
				if (failing.length && !Number.isInteger(failing[0].total)) problems.push(`${where}: the case has results but no counts`);
				else if (failing.length && (failing[0].total !== r.lines.length || failing[0].match !== match)) problems.push(`${where}: ${match} / ${r.lines.length} results, but the case counts ${failing[0].match} / ${failing[0].total}`);
				if (!failing.length && r.differ.length) problems.push(`${where}: a matching case has differing results`);
			}
		}
	}
	return problems;
}

// A case's results may carry frames: pictures of what it compares (the Roblox client's frame, the engine's, their
// difference), each a file under the site's frames/ folder that build.mjs --frames copies in, with its pixel size and
// a caption. A frame's path is plain folders and a file name, so it cannot leave that folder.
const FRAME_SRC = /^(?:[A-Za-z0-9][A-Za-z0-9_.-]*\/)*[A-Za-z0-9][A-Za-z0-9_.-]*\.(?:webp|png|jpg)$/;

export function frameProblems(frames, where) {
	if (frames === undefined) return [];
	if (!Array.isArray(frames) || frames.length === 0) return [`${where}: frames is not a list of frames`];
	const problems = [];
	for (const f of frames) {
		if (!isMap(f) || typeof f.src !== 'string' || !FRAME_SRC.test(f.src)) { problems.push(`${where}: a frame has a bad src ${f?.src}`); continue; }
		if (!Number.isInteger(f.width) || !Number.isInteger(f.height) || f.width < 1 || f.height < 1) problems.push(`${where}: frame ${f.src} has a bad size`);
		if (typeof f.caption !== 'string' || !f.caption) problems.push(`${where}: frame ${f.src} has no caption`);
	}
	return problems;
}

// Every frame the results show, by src
export function resultFrames(results) {
	const out = new Set();
	for (const groups of Object.values(results?.categories ?? {})) {
		for (const cases of Object.values(groups ?? {})) {
			for (const r of Object.values(cases ?? {})) for (const f of r?.frames ?? []) out.add(f.src);
		}
	}
	return [...out];
}

// A category's or a group's cases by state: `match`, `close`, `differ` and `notMeasured` add up to `total`, and `notApplicable` is
// outside it. A close case is one of the data's failing cases, and `differ` counts the others.
export function totals(item) {
	const t = { match: 0, close: 0, differ: 0, notMeasured: 0, total: 0, notApplicable: 0 };
	for (const g of item.groups ?? [item]) {
		t.match += g.match;
		const close = g.failing.filter((c) => c.close).length;
		t.close += close;
		t.differ += g.failing.length - close;
		t.notMeasured += g.notMeasured?.length ?? 0;
		t.total += g.total;
		t.notApplicable += g.notApplicable?.length ?? 0;
	}
	return t;
}

// The whole site's cases by state, each counted once: a case that a second category lists too (a night scene that is among the scenes, a
// physics script that is among the scripts) has the same file and name there, up to the folder in front of the name.
export function siteTotals(data) {
	const home = new Map();
	const groups = data.categories.flatMap((cat) => cat.groups.map((g) => {
		const once = (cases = []) => cases.filter((c) => {
			if (!c.path) return true;
			const key = `${c.path}\n${c.name.split('/').at(-1)}`;
			if (!home.has(key)) home.set(key, cat);
			return home.get(key) === cat;
		});
		const passing = once(g.passing), failing = once(g.failing), notMeasured = once(g.notMeasured);
		const match = g.match - ((g.passing?.length ?? 0) - passing.length);
		return { match, failing, notMeasured, notApplicable: g.notApplicable, total: match + failing.length + notMeasured.length };
	}));
	return totals({ groups });
}

// How many of a category's cases were checked on our own PC, matching or not, and when (README.md)
function pcLine(cat) {
	const cases = cat.groups.flatMap((g) => [...g.failing, ...(g.passing ?? [])].filter((c) => c.installed));
	if (!cases.length) return [];
	const days = [...new Set(cases.map((c) => day(c.installed.date)))].sort();
	const when = days.length === 1 ? `on ${date(days[0])}` : `from ${date(days[0])} to ${date(days.at(-1))}`;
	return [`${count(cases.length)} ${cases.length === 1 ? 'case was' : 'cases were'} checked on our own PC with Roblox Studio, ${when}.`];
}

// One decimal, rounded down, so a category that misses even one case never reads 100%.
export function percent(match, total) {
	if (total === 0 || match === 0) return '0%';
	if (match === total) return '100%';
	const tenths = Math.floor((match * 1000) / total);
	return `${Math.floor(tenths / 10)}.${tenths % 10}%`;
}

const count = (n) => n.toLocaleString('en-US');
const day = (iso) => String(iso).slice(0, 10);
const date = (iso) => new Date(`${day(iso)}T00:00:00Z`).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' });
const shortSha = (sha) => String(sha).slice(0, 7);

// The color of a state in a bar, on a results page and in the README picture; what isn't measured stays the track's grey.
// page.css repeats them, with a softer green in the dark.
export const STATE_COLORS = { matches: '#0aac23', close: '#f5c400', differs: '#c42b2b' };

// A name's folder in the site's URLs: lower case, runs of anything but letters, digits and _ as one -.
export function slug(name) {
	return String(name).toLowerCase().replace(/[^a-z0-9_]+/g, '-').replace(/^-+|-+$/g, '') || 'x';
}

// Folders for sibling names, in order, unique among themselves (a second "a b" and "a-b" gets "a-b-2"). A group's
// cases take theirs in its order, the failing ones first, and each is its row's anchor on the group's page.
export function slugs(names) {
	const used = new Set();
	return names.map((name) => {
		const base = slug(name);
		let s = base;
		for (let k = 2; used.has(s); k++) s = `${base}-${k}`;
		used.add(s);
		return s;
	});
}

// A name may break after _ and /, so a long one wraps at its parts, never a letter per line.
const name = (text) => esc(text).replace(/([_/])/g, '$1<wbr>');

// A bar: what matches in green, what is close in yellow, what differs in red and what isn't measured in grey, each at its share of
// the total (and never thinner than a sliver)
function bar({ match, close = 0, differ = 0, notMeasured = 0 }) {
	const parts = [['matches', match], ['close', close], ['differs', differ], ['not-measured', notMeasured]].filter(([, n]) => n > 0);
	return `<span class="bar" aria-hidden="true">${parts.map(([state, n]) => `<span class="${state}" style="flex-grow:${n}"></span>`).join('')}</span>`;
}

// The states a row counts, in their columns, each with its word: a list's head shows the words on a wide screen, the rows on a
// phone (page.css). A list has a column only for the states some row of it has, and a row with none leaves its cell empty, so the
// numbers that are there stand out.
const COUNTED = [['matches', 'match'], ['close', 'close'], ['differs', 'differ'], ['notMeasured', 'notMeasured']];
const hasClose = (data) => data.categories.some((cat) => totals(cat).close > 0);
const counted = (data) => COUNTED.filter(([state]) => state !== 'close' || hasClose(data));
const cls = (state) => (state === 'notMeasured' ? 'not-measured' : state);
const counts = (n, states, titles) => `<span class="counts">${states.map(([state, key]) => (n[key]
	? `<span class="n ${cls(state)}"${titles ? ` title="${esc(MEANINGS[state])}"` : ''}><span class="state">${esc(STATES[state])}</span> ${count(n[key])}</span>`
	: `<span class="n ${cls(state)}"></span>`)).join('')}</span>`;
const heads = (states) => `<div class="row heads" aria-hidden="true">${states.map(([state]) => `<span class="n ${cls(state)}" title="${esc(MEANINGS[state])}">${esc(STATES[state])}</span>`).join('')}</div>`;

// A row of cases (the engine, a category or a group): its name, its bar, the share that matches and how many cases are in each state.
// With a page below it, it is a link to that page.
function row({ label, href, counts: n, tag = 'span' }, states) {
	const head = `<${tag} class="name">${label}</${tag}>`;
	const figures = `${bar(n)}<span class="share">${percent(n.match, n.total)}</span>${counts(n, states, !href)}`;
	return href ? `<a class="row" href="${esc(href)}">${head}${figures}</a>` : `<div class="row">${head}${figures}</div>`;
}

// A case's row: its name, and its bar, share and N / M when it is made of several results. A case that matches as a whole has a
// full green bar, one that differs as a whole a red square. What a close case misses is yellow.
function caseRow({ label, match, total, href, passing, close, tag = 'span' }) {
	const head = `<${tag} class="name">${label}</${tag}>`;
	const figures = Number.isInteger(total) ? `${bar({ match, [close ? 'close' : 'differ']: total - match })}<span class="share">${percent(match, total)}</span><span class="count">${count(match)} / ${count(total)}</span>`
		: passing ? `${bar({ match: 1, differ: 0 })}<span class="share">100%</span><span class="count"></span>`
		: `<span class="square${close ? ' close' : ''}" role="img" aria-label="${esc(close ? STATES.close : STATES.differs)}"></span>`;
	return href ? `<a class="row" href="${esc(href)}">${head}${figures}</a>` : `<div class="row">${head}${figures}</div>`;
}

// A case in a list: its row, with its note as its title
const listed = (c, body) => `<li${c.anchor ? ` id="${esc(c.anchor)}"` : ''}${c.note ? ` title="${esc(c.note)}"` : ''}>${body}</li>`;

// The notes of a list's cases, folded away below it: each once, after the cases it is about, or how many they are (each has it as its title)
function whyBody(list) {
	const notes = new Map();
	for (const c of list) if (c.note) notes.set(c.note, [...(notes.get(c.note) ?? []), c.label]);
	if (!notes.size) return '';
	return `<details class="why"><summary>Why</summary>${[...notes].map(([note, labels]) => `<p><b>${labels.length > 3 ? `${count(labels.length)} cases` : labels.join(', ')}</b> ${esc(note)}</p>`).join('')}</details>`;
}

// The width of a list of cases' counts column: its longest N / M, so the bars line up down the list
function countWidth(items) {
	const longest = Math.max(0, ...items.filter((i) => Number.isInteger(i.total)).map((i) => `${count(i.match)} / ${count(i.total)}`.length));
	return longest ? ` style="--count:${longest}ch"` : '';
}

// A list's rows, with the ones that match in full moved below the rest, each part in its own order, so what still differs leads
// and what matches is still there, in green
const met = (i) => i.counts.total > 0 && i.counts.match === i.counts.total;
const rows = (items) => {
	const states = COUNTED.filter(([, key]) => items.some((i) => i.counts[key] > 0));
	return `<div class="list" style="--states:${states.length}">${heads(states)}<ul class="rows">${[...items.filter((i) => !met(i)), ...items.filter(met)].map((i) => `<li>${row(i, states)}</li>`).join('')}</ul></div>`;
};

function source(data, item) {
	if (!item.path) return '';
	const line = Number.isInteger(item.line) ? `#L${item.line}` : '';
	const href = `https://github.com/${data.repo}/blob/${data.commit}/${item.path.split('/').map(encodeURIComponent).join('/')}${line}`;
	return `<p class="source"><a href="${esc(href)}">${esc(item.path)}</a></p>`;
}

// Roblox's line and the engine's, each with the words where they differ marked: the words (a number is one word) and
// the runs between them that a longest common subsequence of the two lines leaves out. Two lines with no word in
// common, or too long to compare, are left unmarked.
export function marked(roblox, engine) {
	if (engine === null) return [esc(roblox), ''];
	const split = (line) => line.match(/[\p{L}\p{N}_.-]+|[^\p{L}\p{N}_.-]+/gu) ?? [];
	const a = split(roblox), b = split(engine);
	const n = a.length, m = b.length;
	if ((n + 1) * (m + 1) > 4e6) return [esc(roblox), esc(engine)];
	// (table[i * (m + 1) + j]: the longest common subsequence of a[i..] and b[j..])
	const table = new Int32Array((n + 1) * (m + 1));
	for (let i = n - 1; i >= 0; i--) {
		for (let j = m - 1; j >= 0; j--) {
			table[i * (m + 1) + j] = a[i] === b[j] ? table[(i + 1) * (m + 1) + j + 1] + 1 : Math.max(table[(i + 1) * (m + 1) + j], table[i * (m + 1) + j + 1]);
		}
	}
	const keepA = new Array(n).fill(false), keepB = new Array(m).fill(false);
	for (let i = 0, j = 0; i < n && j < m;) {
		if (a[i] === b[j]) { keepA[i++] = true; keepB[j++] = true; } else if (table[(i + 1) * (m + 1) + j] >= table[i * (m + 1) + j + 1]) i++; else j++;
	}
	const word = (token) => /[\p{L}\p{N}]/u.test(token);
	if (!a.some((t, i) => keepA[i] && word(t))) return [esc(roblox), esc(engine)];
	const render = (tokens, keep) => {
		let out = '', open = false;
		for (const [i, token] of tokens.entries()) {
			// (a space between two marked words is marked with them)
			const kept = keep[i] && !(/^\s+$/.test(token) && i > 0 && i < tokens.length - 1 && !keep[i - 1] && !keep[i + 1]);
			if (!kept && !open) { out += '<mark>'; open = true; }
			if (kept && open) { out += '</mark>'; open = false; }
			out += esc(token);
		}
		return open ? `${out}</mark>` : out;
	};
	return [render(a, keepA), render(b, keepB)];
}

// A cause's link from a page `depth` levels below its site: within this site, or across to a sibling's.
function causeHref(data, cause, depth) {
	const root = '../'.repeat(depth);
	return cause.site === data.engine ? `${root}${cause.href}` : `${root}../${ENGINES.find((e) => e.key === cause.site).repo}/${cause.href}`;
}

// A case's results: a square per result in order, green where it matches and red where it differs, or yellow in a close case
// (each square's title is the line, and one that differs links to its row), then Roblox's line beside the engine's for each that differs,
// and under it the failing cases elsewhere that cause it, when they are known.
function resultsBody(data, item, r, depth) {
	const differ = new Map(r.differ);
	const squares = r.lines.map((line, i) => differ.has(i)
		? `<a href="#r${i + 1}" title="${esc(line)}" tabindex="-1"></a>`
		: `<i title="${esc(line)}"></i>`).join('');
	const grid = `<div class="results${item.close ? ' close' : ''}" aria-hidden="true">${squares}</div>`;
	const rows = r.differ.map(([i, line, causes]) => {
		const [left, right] = marked(r.lines[i], line);
		const links = (causes ?? []).map((c) => `<a href="${esc(causeHref(data, c, depth))}">${esc(c.label)}</a>`).join(', ');
		const cause = links ? `<tr class="cause"><td colspan="2">${causes.length > 1 ? 'Causes' : 'Cause'}: ${links}</td></tr>` : '';
		return `<tr id="r${i + 1}"><td data-side="Roblox">${left}</td><td data-side="${esc(data.engine)}">${right}</td></tr>${cause}`;
	}).join('');
	const pairs = rows ? `<table class="pairs"><thead><tr><th>Roblox</th><th>${esc(data.engine)}</th></tr></thead><tbody>${rows}</tbody></table>` : '';
	// (its frames at their own pixel size, narrower only where the page is, each named above it)
	const frames = r.frames ? `<div class="frames">${r.frames.map((f) => `<figure><figcaption aria-hidden="true">${esc(f.caption)}</figcaption><img src="${esc(`${'../'.repeat(depth)}frames/${f.src}`)}" width="${f.width}" height="${f.height}" alt="${esc(f.caption)}" loading="lazy" decoding="async"></figure>`).join('')}</div>` : '';
	return `${grid}${pairs}${frames}${source(data, item)}`;
}

// The folders of a group's cases, in its lists' order, which are also their rows' anchors on the group's page: a link to a case
// on any of the three sites takes its anchor from here
export function caseAnchors(g) {
	const all = [...g.failing, ...(g.passing ?? []), ...(g.notMeasured ?? []), ...(g.notApplicable ?? [])];
	const folders = slugs(all.map((c) => c.name));
	return new Map(all.map((c, k) => [c, folders[k]]));
}

const heading = (state, n) => `<h2>${esc(STATES[state])} <span>${count(n)}</span></h2>`;

// A list of cases by reason, the most common first: [a reason's key, its cases]
function byReason(list) {
	const reasons = new Map();
	for (const c of list) reasons.set(c.reason, [...(reasons.get(c.reason) ?? []), c]);
	return [...reasons].sort((a, b) => b[1].length - a[1].length);
}

// The cases outside the total are in no number on the page, so their list is folded away
const section = (state, n, body) => (state === 'notApplicable'
	? `<details class="apart"><summary>${esc(STATES[state])} <span>${count(n)}</span></summary>${body}</details>`
	: `<section>${heading(state, n)}${body}</section>`);

// How many of a category's cases are in a state, by reason
function reasonsBody(cat, state) {
	const list = cat.groups.flatMap((g) => g[state] ?? []);
	if (!list.length) return '';
	return section(state, list.length, `<ul class="reasons">${byReason(list).map(([key, of]) => `<li><span>${count(of.length)}</span> <span>${esc(reasonText(state, key))}</span></li>`).join('')}</ul>`);
}

// A group's cases in a state, under the reason they share; a reason they all share needs no number of its own
function apartBody(list, state) {
	if (!list.length) return '';
	const named = (c) => listed(c, `<div class="row"><span class="name">${c.url ? `<a href="${esc(c.url)}">${c.label}</a>` : c.label}</span></div>`);
	const reasons = byReason(list);
	return section(state, list.length, reasons.map(([key, of]) => `<h3>${esc(reasonText(state, key))}${reasons.length > 1 ? ` <span>${count(of.length)}</span>` : ''}</h3><ul class="cases">${of.map(named).join('')}</ul>`).join('') + whyBody(list));
}

// A group's cases by state: the ones that differ, worst share first; the close ones, likewise; the ones not measured, by reason; the matching ones in their
// own order, each with a full green bar, and one green row for those the tests do not name; and last the ones outside the total.
// The ones with a result share one N / M width, so their bars line up.
function casesBody(g, kids) {
	const share = (k) => (Number.isInteger(k.total) ? k.match / k.total : 0);
	const worstFirst = [...kids.differs].sort((a, b) => share(a) - share(b));
	const failing = worstFirst.filter((c) => !c.close), close = worstFirst.filter((c) => c.close);
	const passing = [...kids.matches];
	const unnamed = g.match - passing.length;
	if (unnamed > 0) passing.push({ label: `${count(unnamed)} ${passing.length ? 'more' : unnamed === 1 ? 'case' : 'cases'}`, match: unnamed, total: unnamed });
	const width = countWidth([...failing, ...close, ...passing]);
	const cases = (list) => `<ul class="cases"${width}>${list.map((c) => listed(c, caseRow(c))).join('')}</ul>${whyBody(list)}`;
	return [
		failing.length ? `<section>${heading('differs', failing.length)}${cases(failing)}</section>` : '',
		close.length ? `<section>${heading('close', close.length)}${cases(close)}</section>` : '',
		apartBody(kids.notMeasured, 'notMeasured'),
		passing.length ? `<section>${heading('matches', g.match)}${cases(passing)}</section>` : '',
		apartBody(kids.notApplicable, 'notApplicable'),
	].join('');
}

// Every page of the site: [{ dir, html }], dir '' for the engine's page, then '<category>/', '<category>/<group>/' and
// '<category>/<group>/<case>/' for each case that has results.
export function renderSite(data, results = null) {
	const engine = ENGINES.find((e) => e.key === data.engine);
	const pages = [];
	const page = (dir, crumbs, body) => pages.push({ dir, html: shell(data, engine, crumbs, body) });

	const catKids = data.categories.map((cat) => ({ cat, label: esc(cat.name), href: `${cat.id}/`, counts: totals(cat) }));
	page('', [], catKids.length ? rows(catKids) : '<p>No categories yet</p>');

	for (const { cat, counts } of catKids) {
		const groupSlugs = slugs(cat.groups.map((g) => g.name));
		// (a group with nothing in its total has no row and no page: its cases are among the category's that don't apply)
		const groupKids = cat.groups.map((g, i) => ({ g, label: esc(g.title ?? g.name), href: `${groupSlugs[i]}/`, counts: totals(g) })).filter((k) => k.counts.total > 0);
		const catCrumb = { label: cat.name, counts };
		// (how it is measured: a page of its own beside the groups', its folder unique among theirs)
		const how = [cat.match, ...(cat.roblox ? [`Compared with ${cat.roblox}.`] : []), ...(cat.how ?? []), ...pcLine(cat), COUNTING];
		const howDir = slugs([...cat.groups.map((g) => g.name), 'How']).at(-1);
		page(`${cat.id}/`, [catCrumb], `${rows(groupKids)}${reasonsBody(cat, 'notMeasured')}${reasonsBody(cat, 'notApplicable')}<p class="more"><a href="${howDir}/">How it's measured</a></p>`);
		page(`${cat.id}/${howDir}/`, [catCrumb, { label: "How it's measured" }], `<div class="how" data-prose>${how.map((p) => `<p>${esc(p)}</p>`).join('')}</div>`);

		for (const { g, href, counts: groupCounts } of groupKids) {
			const groupDir = `${cat.id}/${href}`;
			const groupCrumb = { label: g.title ?? g.name, counts: groupCounts };
			const anchors = caseAnchors(g);
			const measured = (c, passing) => {
				const r = own(own(own(results?.categories, cat.id), g.name), c.name);
				const figures = r ? { match: r.lines.length - r.differ.length, total: r.lines.length } : { match: c.match, total: c.total };
				return { ...c, ...figures, r, passing, label: name(c.name), href: r ? `${anchors.get(c)}/` : undefined, anchor: anchors.get(c) };
			};
			const apart = (c) => ({ ...c, label: name(c.name), anchor: anchors.get(c) });
			const kids = {
				differs: g.failing.map((c) => measured(c, false)),
				matches: (g.passing ?? []).map((c) => measured(c, true)),
				notMeasured: (g.notMeasured ?? []).map(apart),
				notApplicable: (g.notApplicable ?? []).map(apart),
			};
			page(groupDir, [catCrumb, groupCrumb], casesBody(g, kids));

			for (const kid of [...kids.differs, ...kids.matches].filter((k) => k.r)) {
				page(`${groupDir}${kid.href}`, [catCrumb, groupCrumb, { label: kid.name, match: kid.match, total: kid.total, close: kid.close }], resultsBody(data, kid, kid.r, 3));
			}
		}
	}
	return pages;
}

// A page: the tabs to the three engines' sites, the breadcrumb (each crumb a link but the last; none on the engine's own page), the
// current item's own row (the engine's is its total), then its body. crumbs are the levels below the engine, each { label } with its `counts` (a category or a group) or its
// `match` and `total` (a case).
function shell(data, engine, crumbs, body) {
	const depth = crumbs.length;
	const up = (n) => '../'.repeat(n) || './';
	const tabs = ENGINES.map((e) => e.key === engine.key
		? `<a href="${up(depth)}" aria-current="page">${esc(e.key)}</a>`
		: `<a href="${'../'.repeat(depth)}../${esc(e.repo)}/">${esc(e.key)}</a>`).join('');
	const trail = [{ label: engine.key }, ...crumbs];
	const crumbItems = trail.map((c, k) => (k === depth
		? `<li aria-current="page">${name(c.label)}</li>`
		: `<li><a href="${up(depth - k)}">${name(c.label)}</a></li>`)).join('');
	const current = crumbs.at(-1) ?? { label: engine.key, counts: data.categories.length ? siteTotals(data) : undefined };
	const label = name(current.label);
	const ownRow = current.counts ? `<div class="own">${row({ label, counts: current.counts, tag: 'h1' }, COUNTED)}</div>\n`
		: current.total !== undefined ? `<div class="own case"${countWidth([current])}>${caseRow({ label, match: current.match, total: current.total, close: current.close, tag: 'h1' })}</div>\n`
		: `<div class="own"><h1 class="name">${label}</h1></div>\n`;
	const title = [...trail].reverse().map((c) => c.label).join(' · ');
	const repoHref = `https://github.com/${data.repo}`;
	const version = data.version ? ` v${esc(data.version)}` : '';
	return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(title)}: parity with Roblox</title>
<meta name="description" content="How much of what ${esc(engine.key)} does is the same as Roblox, case by case.">
<link rel="stylesheet" href="${up(depth)}page.css">
<script type="module" src="${up(depth)}page.js"></script>
</head>
<body>
<header><a class="site" href="${up(depth)}">Parity with Roblox</a><nav class="tabs" aria-label="Engines">${tabs}</nav></header>
<main>
${depth ? `<nav class="crumbs" aria-label="Breadcrumb"><ol>${crumbItems}</ol></nav>\n` : ''}${ownRow}${body}
</main>
<footer><a href="${esc(repoHref)}">${esc(engine.repo)}</a>${version} · <a href="${esc(`${repoHref}/commit/${data.commit}`)}">${esc(shortSha(data.commit))}</a> · ${esc(date(data.measured))}</footer>
</body>
</html>
`;
}

// The picture a README embeds (build.mjs writes summary.svg and summary-dark.svg): this engine's categories as the
// page's rows, each with its share, how many cases are in each state and its bar. The text takes GitHub's own light and
// dark inks, as the picture sits on a GitHub page.
const SUMMARY_THEMES = {
	light: { ink: '#1f2328', muted: '#59636e', track: '#d1d9e0' },
	dark: { ink: '#e6edf3', muted: '#9198a1', track: '#3d444d' },
};

export function renderSummarySvg(data, theme = 'light') {
	const c = SUMMARY_THEMES[theme];
	if (!c) throw new Error(`renderSummarySvg: no theme ${theme}`);
	const width = 720, top = 58, step = 52, barTop = 26, barHeight = 10, gap = 2;
	const cats = data.categories.map((cat) => ({ name: cat.name, ...totals(cat) }));
	const height = top + (Math.max(cats.length, 1) - 1) * step + barTop + barHeight + 2;
	const when = `${data.version ? `v${data.version}, ` : ''}${date(data.measured)}`;
	const fill = { ...STATE_COLORS, notMeasured: c.track };
	const states = counted(data);
	// (each state's column: its head, with the color it has in the bars, and its counts, right-aligned at the same edge)
	const [edges, share] = hasClose(data)
		? [{ matches: 440, close: 515, differs: 600, notMeasured: width }, 355]
		: [{ matches: 500, differs: 590, notMeasured: width }, 410];
	const head = states.map(([state]) => `<text x="${edges[state]}" y="46" text-anchor="end"><tspan fill="${fill[state]}">■</tspan> ${esc(STATES[state])}</text>`).join('');
	// (a part too small to see is drawn 4 wide, and the widest one gives up the difference)
	const segments = (t, y) => {
		const parts = states.filter(([, key]) => t[key] > 0);
		const room = width - gap * (parts.length - 1);
		const wide = parts.map(([, key]) => Math.max(4, (t[key] / t.total) * room));
		if (parts.length) wide[wide.indexOf(Math.max(...wide))] -= wide.reduce((a, b) => a + b, 0) - room;
		let x = 0;
		return parts.map(([state], k) => {
			const part = `<rect x="${x.toFixed(2)}" y="${y + barTop}" width="${wide[k].toFixed(2)}" height="${barHeight}" rx="3" fill="${fill[state]}"/>`;
			x += wide[k] + gap;
			return part;
		}).join('');
	};
	const label = cats.length
		? cats.map((t) => `${t.name} ${percent(t.match, t.total)} (${states.map(([state, key]) => `${STATES[state]} ${count(t[key])}`).join(', ')})`).join('; ')
		: 'no categories yet';
	const body = cats.length ? `${head}\n${cats.map((t, i) => {
		const y = top + i * step;
		return `<text x="0" y="${y + 16}">${esc(t.name)}</text><text x="${share}" y="${y + 16}" text-anchor="end" class="f b">${percent(t.match, t.total)}</text>`
			+ states.map(([state, key]) => `<text x="${edges[state]}" y="${y + 16}" text-anchor="end" class="f">${count(t[key])}</text>`).join('')
			+ segments(t, y);
	}).join('\n')}` : `<text x="0" y="${top + 16}" class="m">No categories yet.</text>`;
	return `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}" role="img" aria-labelledby="title">
<title id="title">Parity with Roblox: ${esc(label)}</title>
<style>text{font-family:system-ui,-apple-system,"Segoe UI",Roboto,"Helvetica Neue",Arial,sans-serif;font-size:14px;fill:${c.ink}}.t{font-size:16px;font-weight:700}.m{fill:${c.muted}}.b{font-weight:700}.f{font-variant-numeric:tabular-nums}</style>
<text x="0" y="18" class="t">Parity with Roblox</text>
<text x="${width}" y="18" text-anchor="end" class="m">${esc(when)}</text>
${body}
</svg>
`;
}
