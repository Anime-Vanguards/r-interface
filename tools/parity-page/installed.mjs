// Cases that need a Roblox Studio install (its player scripts, its fonts), which CI does not have: a run on a PC with one is written
// to a small committed file, and the page counts such a case from it (README.md, "Cases that need a Studio install"). The same file
// in every repository with such cases; each has a command of its own that runs them and names each group's sources (r-interface's:
// check-installed.mjs).
//
// The file, data/parity/installed.json (schema 1), holds results only, nothing from the install:
//   { "schema": 1, "repo": "r-interface", "groups": { "<record id>": {
//     "commit": "<sha its cases ran at>", "pins": { "r-engine": "<sha>" }, "studio": "0.751.0.1", "date": "YYYY-MM-DD",
//     "sources": { "<file or folder>": "<digest>" },
//     "cases": { "<case name>": { "result": "pass" | "fail" | "not run" | "unscored", "note": "why it fails, or why that run could not
//       run or score it", "numbers": <the figures behind it, optional> } } } } }
//
// A group's sources are what its cases are made of and run through: its case file, the test helpers it shares and the folders of the
// code under test. The command's configuration names them: [{ path, skip? }] a record id, `skip` a regular expression over the paths
// inside a folder that are left out. A case counts only where CI says it did not run for lack of an install (`needs` and `not_run` in
// CI's record): a case CI ran keeps CI's result. A group is stale, and its cases "not run" again, once a source or a pin differs from
// this checkout's, or the configuration names other sources.
//
// A digest is of the text the repository publishes. Where a checkout holds more than it publishes (a private one, whose export leaves
// out marked parts and whole files), the command gives `publicText(path, bytes)`: the bytes published of that file, null for a file
// that is not. The page is built from the published tree, where every file is hashed as it is, so both get the same digests. One
// function, [`sourceDigests`], makes them for the command that writes the file and for the page that checks it.
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';

export const SCHEMA = 1;
export const NEEDS = 'studio-install';
export const INSTALLED_FILE = 'data/parity/installed.json';
// A case's result in the file: it passed or failed there, or that run could not run it (a font even the install lacks) or score it
const RESULTS = ['pass', 'fail', 'not run', 'unscored'];

const isMap = (value) => !!value && typeof value === 'object' && !Array.isArray(value);
const sha = (...parts) => {
	const hash = createHash('sha256');
	for (const part of parts) hash.update(part);
	return hash.digest('hex');
};
// The digest of the file at `path` of the checkout at `root` as it is published; null for one that is not. (A text's line ends are the
// checkout's own, so they are no change: CRLF counts as LF.) A Cargo manifest or lock file is no source: what it pins is in `pins`.
function fileDigest(root, path, publicText) {
	if (/(^|\/)Cargo\.(toml|lock)$/.test(path)) throw new Error(`${path}: a Cargo file is no source (pins name what it pins)`);
	if (path === INSTALLED_FILE) throw new Error(`${path} is no source of its own groups`);
	const bytes = readFileSync(join(root, path));
	const shown = publicText ? publicText(path, bytes) : bytes;
	return shown === null ? null : sha(Buffer.from(shown).toString('latin1').replace(/\r\n/g, '\n'));
}

// The digest of a file, or of a folder's published files by path, at `path` of the checkout at `root`; null when nothing is there
export function sourceDigest(root, { path, skip }, publicText) {
	const at = join(root, path);
	if (!existsSync(at)) return null;
	if (!statSync(at).isDirectory()) return fileDigest(root, path, publicText);
	const left = skip ? new RegExp(skip) : null;
	const found = readdirSync(at, { recursive: true, withFileTypes: true })
		.filter((e) => e.isFile())
		.map((e) => join(e.parentPath, e.name).slice(at.length + 1).replaceAll('\\', '/'))
		.filter((p) => !left?.test(p))
		.sort();
	const parts = found.map((p) => [p, fileDigest(root, `${path}/${p}`, publicText)]).filter(([, digest]) => digest);
	return sha(...parts.map(([p, digest]) => `${p}\n${digest}\n`));
}

export const sourceDigests = (root, sources, publicText) => Object.fromEntries(sources.map((s) => [s.path, sourceDigest(root, s, publicText)]));

// The problems of an installed.json (an empty list when it is valid)
export function installedProblems(data) {
	if (!isMap(data)) return ['not an object'];
	const problems = [];
	if (data.schema !== SCHEMA) problems.push(`schema is ${data.schema}, expected ${SCHEMA}`);
	if (typeof data.repo !== 'string' || !data.repo) problems.push('missing repo');
	if (!isMap(data.groups)) return [...problems, 'groups is not an object'];
	for (const [id, g] of Object.entries(data.groups)) {
		if (!isMap(g)) { problems.push(`${id}: not an object`); continue; }
		if (!/^[0-9a-f]{40}$/.test(g.commit ?? '')) problems.push(`${id}: commit is no full sha`);
		if (!/^\d{4}-\d{2}-\d{2}$/.test(g.date ?? '')) problems.push(`${id}: date is no YYYY-MM-DD`);
		if (typeof g.studio !== 'string' || !g.studio) problems.push(`${id}: missing studio`);
		if (!isMap(g.pins)) problems.push(`${id}: pins is not an object`);
		if (!isMap(g.sources) || !Object.keys(g.sources).length || !Object.values(g.sources).every((d) => /^[0-9a-f]{64}$/.test(d ?? ''))) problems.push(`${id}: names no sources with their digests`);
		if (!isMap(g.cases) || !Object.values(g.cases).every((c) => isMap(c) && RESULTS.includes(c.result))) problems.push(`${id}: a case's result is none of ${RESULTS.join(', ')}`);
		else if (!Object.values(g.cases).every((c) => ['pass', 'fail'].includes(c.result) || (typeof c.note === 'string' && c.note))) problems.push(`${id}: a case not run or not scored there says no reason`);
	}
	return problems;
}

// Why a recorded group is stale in this checkout, or null
function staleness(root, group, pins, sources, publicText) {
	const repinned = [...new Set([...Object.keys(group.pins), ...Object.keys(pins)])].filter((name) => group.pins[name] !== pins[name]);
	if (repinned.length) return `the ${repinned.join(' and ')} pin changed`;
	if (!sources) return 'the command names no sources for it any more';
	const now = sourceDigests(root, sources, publicText);
	const paths = [...new Set([...Object.keys(group.sources), ...Object.keys(now)])];
	const changed = paths.filter((path) => group.sources[path] !== now[path]);
	return changed.length ? `${changed.join(' and ')} changed` : null;
}

export function readInstalled(root) {
	const file = join(root, INSTALLED_FILE);
	if (!existsSync(file)) return null;
	const data = JSON.parse(readFileSync(file, 'utf8'));
	const problems = installedProblems(data);
	if (problems.length) throw new Error(`${INSTALLED_FILE} is not valid:\n  ${problems.join('\n  ')}`);
	return data;
}

// installed.json of the checkout at `root`, checked against its own `pins` and `sources` (by record id): { groups: { id: group } } with
// the current groups alone, and stale: [{ group, cases, why }]. Null when there is no such file.
export function loadInstalled({ root, pins, sources, publicText }) {
	const data = readInstalled(root);
	if (!data) return null;
	const groups = {}, stale = [];
	for (const [id, group] of Object.entries(data.groups)) {
		const why = staleness(root, group, pins, sources[id], publicText);
		if (why) stale.push({ group: id, cases: Object.keys(group.cases), why });
		else groups[id] = group;
	}
	return { groups, stale };
}

// A CI record ({ total, match, failing, passing }) with each case it could not run for lack of an install counted as the PC's run (the
// maintainers' run) found it: a pass moves to `passing` and a fail stays, with that run's note, each with the run it is from as its
// `installed`. A case that run has no current result for is not run here: it moves to `notRun` with its reason (CI's note and why the
// record does not answer it), out of `total`, a match nor a miss. Every other case stays as CI has it.
export function withInstalled(record, id, installed) {
	const group = installed?.groups[id];
	const stale = installed?.stale?.find((s) => s.group === id);
	const run = group ? { studio: group.studio, date: group.date, commit: group.commit } : null;
	const unanswered = stale ? `the maintainers' run is out of date (${stale.why})` : group ? "the maintainers' run did not record it" : "no maintainers' run has recorded it";
	let touched = false;
	const passing = [], failing = [], notRun = [];
	for (const c of record.failing) {
		if (c.needs !== NEEDS || c.not_run !== true) { failing.push(c); continue; }
		touched = true;
		const entry = group && Object.hasOwn(group.cases, c.name) ? group.cases[c.name] : null;
		const { note, not_run, ...rest } = c;
		if (entry?.result === 'pass') passing.push({ ...rest, installed: run });
		else if (entry?.result === 'fail') failing.push({ ...rest, note: `in the maintainers' run: ${entry.note ?? 'differs'}`, installed: run });
		else notRun.push({ name: c.name, reason: `${note ?? 'needs a Roblox install'}; ${entry ? `the maintainers' run could not run it either: ${entry.note}` : unanswered}`, ...(c.path !== undefined ? { path: c.path } : {}), ...(c.line !== undefined ? { line: c.line } : {}) });
	}
	if (!touched) return record;
	return {
		...record,
		total: record.total - notRun.length,
		match: record.match + passing.length,
		failing,
		passing: [...(record.passing ?? []), ...passing],
		...(notRun.length ? { notRun: [...(record.notRun ?? []), ...notRun] } : {}),
	};
}

// The group a run's `record` makes: its cases that need an install, one result a name (of two cases of one name both must pass). Null
// when it has none; a case that did not run, or a group the command names no `sources` for, stops it. A case may carry `numbers`, the
// figures behind its result (any small JSON value): they are kept, and nothing here reads them.
export function installedGroup(id, record, { root, commit, pins, studio, date, sources, publicText }) {
	const all = [...(record.passing ?? []).map((c) => [c, 'pass']), ...record.failing.map((c) => [c, 'fail'])].filter(([c]) => c.needs === NEEDS);
	if (!all.length) return null;
	if (!sources) throw new Error(`${id} has cases that need a Studio install: name its sources`);
	const cases = {};
	for (const [c, result] of all) {
		if (c.not_run) throw new Error(`${id} / ${c.name} did not run (${c.note}): this PC lacks what it needs`);
		if (Object.hasOwn(cases, c.name) && cases[c.name].result === 'fail') continue;
		cases[c.name] = { result, ...(result === 'fail' ? { note: c.note ?? 'differs' } : {}), ...(c.numbers !== undefined ? { numbers: c.numbers } : {}) };
	}
	const digests = sourceDigests(root, sources, publicText);
	const none = Object.entries(digests).filter(([, digest]) => !digest).map(([path]) => path);
	if (none.length) throw new Error(`${id}: no ${none.join(' or ')}`);
	return { commit, pins, studio, date, sources: digests, cases };
}
