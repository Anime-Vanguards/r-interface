// The Play scenarios' frame 0 (tools/play/README.md "How a step is read"): run.mjs's firstFrame steps a headless run of
// the playground until the character stands at rest, as it stands at the client's frame 0, so a step read there (the
// camera behind it, Camera/follows) reads what it reads while the character keeps standing.
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { evalClient, firstFrame, session } from "../play/run.mjs";
import { PLACES, sameLine } from "../play/scenarios.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const ENGINE = process.env.R_INTERFACE_BIN;

if (!ENGINE || !existsSync(ENGINE)) {
	console.log("play-first-frame: no R_INTERFACE_BIN to run; skipped");
	process.exit(0);
}
const probes = readFileSync(path.join(ROOT, "tools/play/probes.luau"), "utf8");
const scratch = mkdtempSync(path.join(os.tmpdir(), "r-interface-play-first-frame-"));
const game = session(path.resolve(ENGINE), [PLACES.playground, "--headless", "--session", "--fps", "60", "--viewport", "1280x720", "--offline", "--out", scratch], process.env);
try {
	const ready = await game.ready;
	assert.equal(ready.type, "ready");
	assert.ok(!ready.features.includes("players"), "the default session has just one client");
	const probe = (call) => evalClient(game, `${probes}\nreturn ${call}`);
	const first = await firstFrame(game, probe);
	assert.ok(!first.error, first.error);
	const atFirst = (await probe("Probe.view()")).value;
	await game.send({ cmd: "step", frames: 30 });
	const later = (await probe("Probe.view()")).value;
	// (Camera/follows reads frame 0's view within 0.02; a frame 0 before the character stood read it 0.34 low)
	assert.ok(sameLine(atFirst, later, 0.02), `frame 0's view ${atFirst} is not the standing character's ${later}`);
	console.log(`play-first-frame: frame 0 after ${first.frames} frames, the view ${atFirst} as the character keeps standing`);
} finally {
	await game.close();
	rmSync(scratch, { recursive: true, force: true });
}
