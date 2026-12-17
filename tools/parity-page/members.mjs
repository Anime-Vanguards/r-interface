#!/usr/bin/env node
// The documented API a parity page's coverage category counts (README.md, "API coverage"): for each scope file
// data/docs/scope-<area>.json, every property, method, event and callback its classes declare in Roblox's API reference, and
// every item of its enums, written to data/docs/members-<area>.json. The reference is the creator-docs repository
// (github.com/Roblox/creator-docs, content/en-us/reference/engine), read from a local checkout: names only, no text.
//
//   node tools/parity-page/members.mjs --docs <creator-docs checkout> [--scope data/docs/scope-<area>.json ...]
//
// With no --scope it writes every scope file's members. Left out, as no script can use them the same way: deprecated
// members and items, members scripts can't read (security other than None) and NotScriptable ones; a scope may leave out
// more by name (`exclude`, regular expressions over the full name), each with its reason in the scope file.
import { execFileSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
export const DOCS_DIR = join(ROOT, 'data', 'docs');
const KINDS = ['properties', 'methods', 'events', 'callbacks'];

// The members (or enum items) of one reference YAML file: [{ name, kind, tags, deprecated, security }], an enum item with
// its `value` too. The files are
// generated in one fixed shape, so this reads lines rather than YAML: a top-level list key, its items at "  - name: ",
// and each item's tags, deprecation message and security.
export function parseReference(text) {
	const out = [];
	let kind = null;
	let item = null;
	let field = null;
	for (const line of text.split(/\r?\n/)) {
		const top = /^([a-z_]+):(.*)$/.exec(line);
		if (top) {
			kind = KINDS.includes(top[1]) || top[1] === 'items' ? top[1] : null;
			item = null;
			field = null;
			continue;
		}
		if (!kind) continue;
		const start = /^ {2}- name: (.+)$/.exec(line);
		if (start) {
			item = { name: start[1].trim().replace(/^(['"])(.*)\1$/, '$2'), kind, tags: [], deprecated: false, security: 'None' };
			out.push(item);
			field = null;
			continue;
		}
		if (!item) continue;
		const key = /^ {4}([a-z_]+):(.*)$/.exec(line);
		if (key) {
			field = key[1];
			const value = key[2].trim();
			if (field === 'deprecation_message') item.deprecated = value !== "''" && value !== '""' && value !== '';
			if (field === 'security' && value) item.security = value;
			if (field === 'tags' && value.startsWith('[')) item.tags = value.slice(1, -1).split(',').map((t) => t.trim()).filter(Boolean);
			if (field === 'value' && kind === 'items' && /^-?\d+$/.test(value)) item.value = Number(value);
			continue;
		}
		if (field === 'tags') {
			const tag = /^ {6}- (.+)$/.exec(line);
			if (tag) item.tags.push(tag[1].trim());
		} else if (field === 'security') {
			// (a property's security is read and write; a script reading it is what counts)
			const read = /^ {6}read: (.+)$/.exec(line);
			if (read) item.security = read[1].trim();
		} else if (field === 'deprecation_message' && /^ {6}\S/.test(line)) {
			item.deprecated = true;
		}
	}
	return out;
}

const usable = (m) => !m.deprecated && m.security === 'None' && !m.tags.includes('NotScriptable') && !m.tags.includes('Deprecated');

// One scope's members: { source, groups: [{ name, members: [names] }] }
export function scopeMembers(scope, docs, sourceRev) {
	const reference = join(docs, 'content', 'en-us', 'reference', 'engine');
	const excludes = (scope.exclude ?? []).map((e) => new RegExp(`^(?:${e.pattern})$`));
	const groups = scope.groups.map((g) => {
		const members = [];
		const only = g.members ? new Set(g.members) : null;
		for (const cls of g.classes ?? []) {
			const file = join(reference, 'classes', `${cls}.yaml`);
			if (!existsSync(file)) throw new Error(`members: the reference has no class ${cls} (${file})`);
			for (const m of parseReference(readFileSync(file, 'utf8'))) {
				if (!usable(m)) continue;
				if (only && !only.has(m.name)) continue;
				members.push(m.name);
			}
		}
		if (only) for (const want of only) if (!members.includes(want)) throw new Error(`members: ${scope.file}: ${want} is not a documented, usable member of ${g.classes.join(' or ')}`);
		for (const en of g.enums ?? []) {
			const file = join(reference, 'enums', `${en}.yaml`);
			if (!existsSync(file)) throw new Error(`members: the reference has no enum ${en} (${file})`);
			for (const m of parseReference(readFileSync(file, 'utf8'))) if (usable(m)) members.push(`Enum.${en}.${m.name}`);
		}
		return { name: g.name, members: members.filter((name) => !excludes.some((re) => re.test(name))) };
	});
	return { source: `creator-docs@${sourceRev}`, groups };
}

// The docs cases for every enum item in the scopes: one `Item(enum, name, value)` line each, the value the reference
// gives it (native/src/engine/input/docs/enums.luau, run by docs_tests.rs)
export function enumCases(scopes, docs, sourceRev) {
	const reference = join(docs, 'content', 'en-us', 'reference', 'engine');
	const lines = [
		`-- Generated by tools/parity-page/members.mjs --enum-cases from creator-docs@${sourceRev}: do not edit. Every enum item in`,
		'-- data/docs/scope-*.json, a case each that it exists with the value, name and enum the API reference gives it',
		'-- (create.roblox.com/docs/reference/engine/enums/<Enum>).',
		'',
		'local function Item(EnumName, Name, Value)',
		'\tCase("Enum." .. EnumName .. "." .. Name, "Value " .. Value, function()',
		'\t\tlocal Type = (Enum :: any)[EnumName]',
		'\t\tlocal It = Type[Name]',
		'\t\tEq(It.Value, Value, "Value")',
		'\t\tEq(It.Name, Name, "Name")',
		'\t\tEq(It.EnumType, Type, "EnumType")',
		'\tend, { line = debug.info(2, "l") })',
		'end',
	];
	const seen = new Set();
	for (const scope of scopes) {
		const excludes = (scope.exclude ?? []).map((e) => new RegExp(`^(?:${e.pattern})$`));
		for (const g of scope.groups) {
			for (const en of g.enums ?? []) {
				if (seen.has(en)) continue;
				seen.add(en);
				lines.push('', `-- ${en}`);
				for (const m of parseReference(readFileSync(join(reference, 'enums', `${en}.yaml`), 'utf8'))) {
					if (!usable(m) || m.value === undefined || excludes.some((re) => re.test(`Enum.${en}.${m.name}`))) continue;
					lines.push(`Item(${JSON.stringify(en)}, ${JSON.stringify(m.name)}, ${m.value})`);
				}
			}
		}
	}
	return `${lines.join('\n')}\n`;
}

export const ENUM_CASES = join(ROOT, 'native', 'src', 'engine', 'input', 'docs', 'enums.luau');

export function scopeFiles(dir = DOCS_DIR) {
	return existsSync(dir) ? readdirSync(dir).filter((f) => /^scope-[a-z0-9-]+\.json$/.test(f)).sort().map((f) => join(dir, f)) : [];
}

export const membersFileOf = (scopeFile) => join(dirname(scopeFile), basename(scopeFile).replace(/^scope-/, 'members-'));

function main(argv) {
	const opts = { scope: [] };
	for (let i = 0; i < argv.length; i += 2) {
		const key = argv[i].replace(/^--/, '');
		if (key === 'scope') opts.scope.push(resolve(argv[i + 1]));
		else opts[key] = argv[i + 1];
	}
	if (!opts.docs) throw new Error('usage: members.mjs --docs <creator-docs checkout> [--scope data/docs/scope-<area>.json ...] [--enum-cases input]');
	const rev = execFileSync('git', ['-C', opts.docs, 'rev-parse', 'HEAD'], { encoding: 'utf8' }).trim();
	if (opts['enum-cases']) {
		// (the input scope's enums: other lanes' scopes write their own enum cases, if any)
		const scopes = scopeFiles().filter((f) => basename(f) === `scope-${opts['enum-cases']}.json`).map((f) => JSON.parse(readFileSync(f, 'utf8')));
		if (!scopes.length) throw new Error(`members: no data/docs/scope-${opts['enum-cases']}.json`);
		writeFileSync(ENUM_CASES, enumCases(scopes, opts.docs, rev));
		console.log(`${basename(ENUM_CASES)}: ${readFileSync(ENUM_CASES, 'utf8').split('\n').filter((l) => l.startsWith('Item(')).length} enum items`);
		return;
	}
	for (const file of opts.scope.length ? opts.scope : scopeFiles()) {
		const scope = { ...JSON.parse(readFileSync(file, 'utf8')), file: basename(file) };
		const members = scopeMembers(scope, opts.docs, rev);
		writeFileSync(membersFileOf(file), `${JSON.stringify(members, null, '\t')}\n`);
		console.log(`${basename(membersFileOf(file))}: ${members.groups.reduce((n, g) => n + g.members.length, 0)} members in ${members.groups.length} groups`);
	}
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
	try {
		main(process.argv.slice(2));
	} catch (error) {
		console.error(error.message);
		process.exit(1);
	}
}
