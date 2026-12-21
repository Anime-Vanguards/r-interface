// Exercise the place and check that all its scripts run. The lines are observations only.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { play } from "../play/run.mjs";
import { checkScenarios, HERE, id, loadScenarios, PLACES, ROOT } from "../play/scenarios.mjs";

const read = file => readFileSync(file, "utf8").replaceAll("\r\n", "\n");
const place = read(join(ROOT, PLACES.relay));
for (const script of ["Relay.client", "Relay.server", "PlayerModule"]) {
	const source = read(join(HERE, "place", script + ".luau"));
	assert.ok(place.includes(`<![CDATA[${source}]]>`), `regenerate relay.rbxlx with the current ${script}`);
}

const scored = loadScenarios();
const trials = JSON.parse(read(join(HERE, "relay.json")));
assert.ok(trials.length);
assert.deepEqual(checkScenarios({ groups: scored.groups, scenarios: [...scored.scenarios, ...trials] }), []);
const probes = read(join(HERE, "probes.luau"));
const binary = process.platform === "win32" ? "r-interface.exe" : "r-interface";
const engine = resolve(process.argv[2] ?? process.env.R_INTERFACE_BIN ?? join(ROOT, "native/target/release", binary));
assert.ok(existsSync(engine), `no r-interface executable at ${engine}`);
for (const trial of trials) {
	assert.equal(trial.place, "relay");
	assert.equal(trial.needs, undefined);
	const { lines, error, note } = await play(trial, { engine }, probes);
	assert.ok(lines, `${id(trial)}: ${error ?? note}`);
	console.log(id(trial));
	for (const [i, step] of trial.steps.entries()) {
		const prefix = step.label + ": ";
		const line = lines[i];
		assert.ok(line?.startsWith(prefix), `step not reached: ${step.label}`);
		const value = line.slice(prefix.length);
		assert.ok(value && !/^(error |never ready: |undefined$)/.test(value), line);
		// A pending reply is a useful intermediate reading. A missing reply at the end means the exchange never finished.
		if (step.probe === "ticket" && i === trial.steps.length - 1) assert.doesNotMatch(value, /\bpending\b/);
		console.log("  " + line);
	}
}
