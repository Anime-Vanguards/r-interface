import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { UsageError } from "../../cli/actions.mjs";
import { parseArgs, record, render, sequence } from "../../cli/r-interface.mjs";

test("record passes the device and ordered client profile layers to the engine", async t => {
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "record-profile-"));
	t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
	const harness = path.join(dir, "run.luau");
	fs.writeFileSync(harness, "return function() end\n");
	const layer = path.join(dir, "client.json");
	fs.writeFileSync(layer, JSON.stringify({ identity: { name: "First", userId: 123 } }));
	const result = await record(parseArgs([
		"--harness", harness, "--roots", path.resolve("tools/tests/oracle-root"), "--offline", "--no-snapshots",
		"--out", path.join(dir, "out"), "--seconds", "0.1", "--device", "phone", "--viewport", "1920x1080@physical", "--scale", "1.5",
		"--profile", "work", "--profile-out", path.join(dir, "profile"),
		"--client-profile", layer, "--client-profile", '{"identity":{"name":"Second"}}',
	]));
	assert.equal(result.status, "ok");
	assert.equal(result.clientProfile.profile.device.kind, "phone");
	assert.deepEqual(result.clientProfile.profile.device.viewport, [1280, 720]);
	assert.equal(result.clientProfile.profile.identity.userId, 123);
	assert.equal(result.clientProfile.profile.identity.name, "Second");
	assert.ok(fs.existsSync(path.join(dir, "profile", "profile.json")));
});

test("a loopback recording runs its harness on the selected snapshot and client", async t => {
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "record-loopback-"));
	t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
	const harness = path.join(dir, "run.luau");
	fs.writeFileSync(harness, 'return { Server = function() assert(workspace:FindFirstChild("Marker")) end, Client = function() end }\n');
	const place = path.join(dir, "place.rbxlx");
	fs.writeFileSync(place, '<roblox version="4"><Item class="Workspace"><Properties/><Item class="Folder"><Properties><string name="Name">Marker</string></Properties></Item></Item></roblox>');
	const args = parseArgs([
		"--harness", harness, "--roots", path.resolve("tools/tests/oracle-root"), "--snapshot", place, "--offline",
		"--out", path.join(dir, "out"), "--seconds", "0.2", "--run-context", "loopback", "--latency", "2",
		"--client-profile", '[{"identity":{"name":"One","userId":123}}]', "--record-side", "client:123",
	]);
	const result = await record(args);
	assert.equal(result.status, "ok");
	assert.equal(result.runContext, "loopback");
	assert.equal(result.loopback.latency, 2);
	await assert.rejects(record({ ...args, out: path.join(dir, "invalid"), "record-side": "client:456" }), /no client of the run is user 456/);
});

test("cost options fail before rendering or recording", async () => {
	for (const run of [render, sequence, record]) {
		for (const option of ["--cost", "--memory", "--excluded-textures", "--excluded-textures=skip.json", "--preset"]) {
			await assert.rejects(run(parseArgs([option])), error => error instanceof UsageError && error.message.includes("r-object cost"));
		}
	}
});

test("a missing record option value fails before the harness runs", async () => {
	for (const key of ["snapshot", "client-profile", "device", "viewport", "viewport-from", "run-context", "latency", "record-side"]) {
		await assert.rejects(record(parseArgs([`--${key}`])), error => error instanceof UsageError && error.message.includes(`--${key} needs a value`));
	}
});
