// The Play probes (tools/play/README.md, "Probes"): studio-probes.luau's, each with how it runs (probe-cases.json) and what
// Studio printed for it (data/studio/play/probes.json, once recorded). run.mjs plays them in r-interface play and the parity
// page's collect.mjs compares the two lines; the recording runs the same texts in a Studio play test.
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { DEVICES, HERE, PLACES, ROOT, checkEvents } from './scenarios.mjs';

export const PROBES_FILE = 'tools/play/studio-probes.luau';
export const PROBES_CAPTURE = 'data/studio/play/probes.json';
// (note: why the case reads what it reads, for whoever changes it; covers: documented members the case checks, which match when it does)
const FIELDS = {
	needs: 'string',
	place: 'string', setup: 'string', tol: 'number', sound: 'boolean', left: 'string', note: 'string', device: 'string', viewport: 'object', events: 'object', clients: 'number', character: 'boolean', settings: 'object', covers: 'object',
};
// The longest a probe may take, in frames at 60 a second (one waits 200 s for Player.Idled)
export const PROBE_FRAMES = 15_000;

// One probe per `Probe("<group>", "<name>", ...)` line: [{ n, group, name, line }]
export function studioProbes(text) {
	const out = [];
	for (const [k, line] of text.split(/\r?\n/).entries()) {
		const m = /^Probe\("([^"]+)", "([^"]+)", /.exec(line);
		if (m) out.push({ n: out.length + 1, group: m[1], name: m[2], line: k + 1 });
	}
	return out;
}

export const probeId = (p) => `${p.group}/${p.name}`;

// Player scripts and the samples used to measure built-in sound levels come from a Studio install.
export const probeNeedsStudio = (p) => p.place === 'roblox-scripts' || p.needs === 'studio';

// Checks probe-cases.json against the probes and the setups there are; returns the problems found
export function checkProbeCases(cases, probes, setups) {
	const problems = [];
	const known = new Set(probes.map(probeId));
	if (known.size !== probes.length) problems.push(`${PROBES_FILE}: two probes have one name`);
	for (const [key, value] of Object.entries(cases)) {
		if (key === '$comment') continue;
		if (!known.has(key)) problems.push(`probe-cases.json: no probe ${key}`);
		for (const [field, v] of Object.entries(value)) if (FIELDS[field] !== typeof v) problems.push(`probe-cases.json: ${key}: bad ${field}`);
		if (value.place !== undefined && !PLACES[value.place]) problems.push(`probe-cases.json: ${key}: no place ${value.place}`);
		if (value.needs !== undefined && value.needs !== 'studio') problems.push(`probe-cases.json: ${key}: bad needs`);
		if (value.setup !== undefined && !setups.has(value.setup)) problems.push(`probe-cases.json: ${key}: no setup ${value.setup}`);
		if (value.tol !== undefined && !(value.tol >= 0)) problems.push(`probe-cases.json: ${key}: bad tol`);
		if (value.device !== undefined && !DEVICES.includes(value.device)) problems.push(`probe-cases.json: ${key}: no device ${value.device}`);
		if (value.viewport !== undefined && !(Array.isArray(value.viewport) && value.viewport.length === 2 && value.viewport.every((n) => Number.isInteger(n) && n > 0))) problems.push(`probe-cases.json: ${key}: bad viewport`);
		if (value.clients !== undefined && !(Number.isInteger(value.clients) && value.clients >= 1 && value.clients <= 64)) problems.push(`probe-cases.json: ${key}: bad clients`);
		if (value.settings !== undefined && !Object.values(value.settings).every((v) => typeof v === 'string')) problems.push(`probe-cases.json: ${key}: bad settings`);
		if (value.covers !== undefined && !(Array.isArray(value.covers) && value.covers.length && value.covers.every((v) => typeof v === 'string'))) problems.push(`probe-cases.json: ${key}: bad covers`);
		if (value.events !== undefined) problems.push(...(Array.isArray(value.events) ? checkEvents(value.events, PROBE_FRAMES) : ['bad events']).map((problem) => `probe-cases.json: ${key}: ${problem}`));
	}
	return problems;
}

// Every probe with how it runs: [{ n, group, name, line, place, setup?, tol?, sound?, left? }]
export function loadProbes() {
	const probes = studioProbes(readFileSync(join(ROOT, PROBES_FILE), 'utf8'));
	const cases = JSON.parse(readFileSync(join(HERE, 'probe-cases.json'), 'utf8'));
	const setups = new Set([...readFileSync(join(HERE, 'probe-setups.luau'), 'utf8').matchAll(/^Setups\["([^"]+)"\] = /gm)].map((m) => m[1]));
	const problems = checkProbeCases(cases, probes, setups);
	if (problems.length) throw new Error(problems.join('\n'));
	return probes.map((p) => ({ place: 'playground', ...p, ...cases[probeId(p)] }));
}

// Studio's lines: { source, studio, probes: { "<group>/<name>": { line } } }, or null while nothing is recorded
export function loadProbeCapture(root = ROOT) {
	const file = join(root, PROBES_CAPTURE);
	return existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : null;
}

// The server's text for a probe's setup, or null for one without
export function setupText(p) {
	if (!p.setup) return null;
	return `${readFileSync(join(HERE, 'probe-setups.luau'), 'utf8').replace(/\r\n/g, '\n')}\nSetups[${JSON.stringify(p.setup)}]()\nreturn ${JSON.stringify(p.setup)}\n`;
}

// The client's text for a probe: the probes' file, then `after`, which reads the probe's line from __Run(), an error as a
// line of its own. The probe runs once the character has stood for a second (or a
// second after the start, in a place that spawns none).
export function probeText(p, after) {
	const source = readFileSync(join(ROOT, PROBES_FILE), 'utf8').replace(/\r\n/g, '\n');
	const end = /\nreturn Probes\s*$/;
	if (!end.test(source)) throw new Error(`${PROBES_FILE} does not end with return Probes`);
	return source.replace(end, () => `
local function __Run()
${p.character === false ? '' : `	local Character = Player.Character or Player.CharacterAdded:Wait()
	Character:WaitForChild("HumanoidRootPart")
`}	Waits(1)
	local Ok, Line = pcall(Probes[${p.n}].run)
	return if Ok then tostring(Line) else "error " .. tostring(Line)
end
${after}
`);
}
