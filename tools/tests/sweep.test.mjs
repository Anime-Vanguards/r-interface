// The sweep tools (tools/sweep) without Studio: where a node's pixels are, what their caches are keyed by, and what an export says
// when Lune is missing.
//
//   node --test tools/tests/sweep.test.mjs
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { deviceBounds, engineKey, snappedBox } from "../sweep/attribute.mjs";

test("a node's box has its edges where the renderer puts them", () => {
	// 10.33333 at 1.5x is 15.499995, which is drawn from pixel 16 (native/src/render/geometry.rs snap_device)
	assert.deepEqual(snappedBox({ rect: [10.33333, 10, 20, 20] }, 1.5), [16, 15, 46, 45]);
	assert.deepEqual(snappedBox({ rect: [10.4988, 0, 10, 10] }, 1), [10, 0, 20, 10]);
	assert.deepEqual(snappedBox({ rect: [0, 0, 100, 100], clip: [10.33333, 0, 20, 100] }, 1.5), [16, 0, 46, 150]);
	assert.deepEqual(deviceBounds({ rect: [0, 0, 100, 100], clip: [10.33333, 0, 20, 100] }, 1.5).slice(0, 1), [16]);
});

test("an engine rebuilt under the same name is another engine to the caches", () => {
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-sweep-"));
	try {
		const engine = path.join(dir, "r-interface.exe");
		fs.writeFileSync(engine, "one");
		const before = engineKey(engine);
		assert.equal(engineKey(engine), before);
		fs.writeFileSync(engine, "another");
		assert.notEqual(engineKey(engine), before);
	} finally {
		fs.rmSync(dir, { recursive: true, force: true });
	}
});

test("an asset export without Lune says so before it asks Studio, and leaves nothing behind", () => {
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-no-lune-"));
	try {
		// (no Lune in the home folder or on PATH, and no Studio bridge on port 9)
		const env = { ...process.env, HOME: dir, USERPROFILE: dir, PATH: "", Path: "", R_INTERFACE_LUNE: "", R_INTERFACE_STUDIO_MCP_PORT: "9" };
		const out = path.join(dir, "snapshot");
		const run = spawnSync(process.execPath, [fileURLToPath(new URL("../sweep/studio-assets.mjs", import.meta.url)), "--all-gui", "--studio", "none", "--out", out], { encoding: "utf8", windowsHide: true, env });
		assert.equal(run.status, 1);
		assert.match(run.stderr, /^studio-assets: Lune 0\.10\.4 is needed to write the snapshot \(.*\): run `rokit install`/);
		assert.deepEqual(fs.readdirSync(dir), []);
	} finally {
		fs.rmSync(dir, { recursive: true, force: true });
	}
});
