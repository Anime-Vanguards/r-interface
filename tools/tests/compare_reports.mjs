// An `r-interface compare` report is read only with the engine that drew it (cli/compare.mjs readReport). The offline
// run draws its ViewportFrames for the graphics quality level of the capture (captureQuality, withCaptureQuality).
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { captureQuality, captureRenderArgs, compareLayout, engineIdentity, readReport, withCaptureQuality } from "../../cli/compare.mjs";

const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-compare-reports-"));
try {
	const input = { viewport: "768x432", "viewport-from": "source.png", "profile-out": "profiles" };
	const primary = captureRenderArgs(input, dir);
	const ideal = captureRenderArgs(primary, dir, true);
	assert.equal(primary.viewport, "768x432");
	assert.equal(primary["viewport-from"], undefined);
	assert.equal(primary["profile-out"], "profiles");
	assert.equal(ideal["profile-out"], path.join("profiles", "ideal"));
	assert.equal(ideal.out, path.join(dir, "r-interface-ideal"));
	assert.equal(captureRenderArgs({}, dir, true)["profile-out"], undefined);
	assert.equal(input["viewport-from"], "source.png");
	const engine = path.join(dir, "engine.exe");
	fs.writeFileSync(engine, "one build");
	const out = path.join(dir, "fixture");
	fs.mkdirSync(out);
	assert.throws(() => readReport(out, engine), /no report/);
	// A report from before reports named their engine
	fs.writeFileSync(path.join(out, "report.json"), JSON.stringify({ pixels: { over2: 521 } }));
	assert.throws(() => readReport(out, engine), /does not say which engine/);
	// This engine's report reads
	const identity = engineIdentity(engine);
	assert.equal(identity.sha256.length, 64);
	fs.writeFileSync(path.join(out, "report.json"), JSON.stringify({ engine: identity, pixels: { over2: 0 } }));
	assert.equal(readReport(out, engine).pixels.over2, 0);
	// The engine rebuilt since: the report is an error, not a number
	fs.writeFileSync(engine, "another build");
	assert.throws(() => readReport(out, engine), /another engine/);

	// A scene's rect is the area an object covers; Studio's AbsoluteSize can be negative
	const nodes = [{ id: 1, class: "Frame", name: "StoryTarget", path: "CoreGui.StoryTarget", rect: [0, 0, 400, 300] }, { id: 2, parent: 1, class: "Frame", name: "A", path: "CoreGui.StoryTarget.A", rect: [16, 20, 44, 28] }];
	const layout = compareLayout([{ path: "/A", class: "Frame", x: 70, y: 68, w: -44, h: -28 }], { nodes }, 1, [10, 20]);
	assert.deepEqual([layout.matched, layout.exact, layout.rows[0].studio], [1, 1, [16, 20, 44, 28]]);

	// The capture's quality level: Studio's as it answered around the picture, with a line unless it is the top one
	const studio = (before, after) => captureQuality({ quality: { before, after } });
	assert.deepEqual(studio("21", "21"), { level: 21, known: true, line: null });
	assert.deepEqual(studio("10", "10"), { level: 10, known: true, line: "Studio drew at graphics quality level 10 of 21: ViewportFrames are drawn for level 10 here too, so their edges can differ from a plain render's" });
	// Automatic moved it during the capture: the reading after the picture, and the line says so
	assert.equal(studio("14", "18").level, 18);
	assert.match(studio("14", "18").line, /level 18 of 21, moved from 14 while it was captured/);
	assert.match(studio("17", "21").line, /level 21 of 21, moved from 17/);
	assert.equal(studio(undefined, "12").level, 12);
	assert.equal(studio("12", undefined).level, 12);
	// No level, or none of Roblox's: 21, and the line says why
	for (const [before, after, why] of [[undefined, undefined, /Studio did not answer/], ["0", "0", /Studio answered 0\)/], ["22", "22", /answered 22/], ["10.5", "nil", /answered 10\.5, then nil/], ["-1", "-1", /answered -1/]]) {
		const { level, known, line } = studio(before, after);
		assert.deepEqual([level, known], [21, false], `${before} ${after}`);
		assert.match(line, why);
		assert.match(line, /ViewportFrames are drawn for level 21$/);
	}
	// A capture from before captures recorded it
	assert.match(captureQuality({}).line, /no record of it; --recapture reads it.*level 21$/);
	// The offline run gets it, and the variable is as before afterwards
	const before = process.env.R_INTERFACE_VIEWPORT_QUALITY;
	assert.equal(await withCaptureQuality(10, async () => process.env.R_INTERFACE_VIEWPORT_QUALITY), "10");
	await assert.rejects(withCaptureQuality(10, async () => { throw new Error("no render"); }), /no render/);
	assert.equal(process.env.R_INTERFACE_VIEWPORT_QUALITY, before);
} finally {
	fs.rmSync(dir, { recursive: true, force: true });
}
console.log("compare reports: ok");
