import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { UsageError } from "../../cli/actions.mjs";
import { parseArgs, profileArgs, projectRoots, record, recordArgs, render, resolveViewport, runtimeArgs, sequence, sequenceFrames } from "../../cli/r-interface.mjs";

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

test("a counter list cannot be overwritten or silently dropped", async () => {
	for (const run of [render, sequence, record]) {
		assert.throws(() => parseArgs([run.name, "--profile", "hw", "--profile-counters", "cycles", "--profile-counters=instructions"]), /once/);
		for (const kinds of [[], ["--profile"]]) {
			await assert.rejects(run(parseArgs([run.name, ...kinds, "--profile-counters=cycles"])), /--profile-counters requires/);
		}
	}
});

test("cost options fail before rendering or recording", async () => {
	for (const run of [render, sequence, record]) {
		for (const option of ["--cost", "--memory", "--excluded-textures", "--excluded-textures=skip.json", "--preset",
			"--excluded-meshes=skip.json", "--no-pixels", "--pixel-scale", "--size", "--quality", "--saved-quality", "--saved-quality=3"]) {
			await assert.rejects(run(parseArgs([option])), error => error instanceof UsageError && error.message.includes("r-object cost"));
		}
	}
});

test("unsupported options fail before creating output", async t => {
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "unsupported-options-"));
	t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
	const out = path.join(dir, "out");
	const source = path.join(dir, "source.luau");
	fs.writeFileSync(source, "");
	for (const run of [render, sequence, record]) {
		const options = ["--loopback", "--dpi-scale=1.25", "--render-level=5"];
		if (run !== record) options.push("--snapshot=place.rbxl", "--physics=off", "--animations=dir", "--streaming=128", "--receive-buffer", "--frame-times=clock.json");
		for (const option of options) {
			// A bare --git-ref stops a regression before any engine can run, but after a render would create its output.
			const args = parseArgs([run.name, run === record ? "--harness" : "--fixture", source, "--out", out, "--git-ref", option]);
			await assert.rejects(run(args), error => error instanceof UsageError && error.message.includes(run.name) && error.message.includes(option.split("=")[0]));
			assert.ok(!fs.existsSync(out));
		}
	}
});

test("a missing option value cannot be hidden by a later occurrence", () => {
	for (const key of ["snapshot", "client-profile", "device", "viewport", "viewport-from", "run-context", "latency", "record-side",
		"seconds", "fps", "profile-out", "profile-counters", "scale", "physics", "animations", "streaming", "frame-times"]) {
		const flag = `--${key}`;
		for (const argv of [[flag], [flag, flag, "value"], [flag + "="], [flag, " "]]) {
			assert.throws(() => parseArgs(argv), error => error instanceof UsageError && error.message.includes(flag), argv.join(" "));
		}
	}
	for (const argv of [["--profile="], ["--profile", "--profile", "work"], ["--profile=work", "--profile"]]) {
		assert.throws(() => parseArgs(argv), /--profile/);
	}
	assert.deepEqual(profileArgs(parseArgs(["--profile"])), ["--profile"]);
});

test("scale must be finite and positive, even without a physical viewport", () => {
	for (const scale of ["0", "-1", "abc", "Infinity", true]) {
		assert.throws(() => resolveViewport({ scale }), error => error instanceof UsageError && error.message.includes("--scale"));
		assert.throws(() => parseArgs(["render", `--scale=${scale}`, "--scale", "1"]), /--scale/);
	}
	assert.equal(resolveViewport({ viewport: "960x540@physical" }), "640x360");
});

test("joined UI and sequence options preserve scale, timing, snapshots and profiling", () => {
	const args = parseArgs(["sequence", "--duration=2", "--fps=24", "--viewport=960x540", "--scale=1.25", "--snapshot-dir=assets",
		"--profile=work", "--profile-counters=instructions,cycles", "--client-profile={\"name\":\"a=b\"}"]);
	assert.equal(sequenceFrames(args), 48);
	const argv = runtimeArgs(args);
	assert.equal(argv[argv.indexOf("--viewport") + 1], "960x540");
	assert.equal(argv[argv.indexOf("--scale") + 1], "1.25");
	assert.equal(argv[argv.indexOf("--snapshot-dir") + 1], path.resolve("assets"));
	assert.equal(argv[argv.indexOf("--client-profile") + 1], '{"name":"a=b"}');
	assert.deepEqual(profileArgs(args), ["--profile", "work", "--profile-counters", "instructions,cycles"]);
});

test("record resolves the caller's paths and sends native controls in order", async t => {
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "record-args-"));
	const cwd = process.cwd();
	t.after(() => {
		process.chdir(cwd);
		fs.rmSync(dir, { recursive: true, force: true });
	});
	process.chdir(dir);
	fs.writeFileSync("run.luau", "");
	const args = parseArgs(["record", "--harness", "run.luau", "--roots", "first;second", "--out", "out", "--device=phone",
		"--viewport=960x540@physical", "--scale=1.25", "--run-context=loopback", "--receive-buffer", "--physics", "off", "--streaming=128",
		"--animations", "one;two", "--animations=three", "--frame-times", "clock.json", "--snapshot=a.rbxl", "--snapshot", "b.rbxl",
		"--profile=work", "--profile-out=stats", "--profile-counters=cycles", "--unrelated"]);
	const absolute = name => path.resolve(name);
	assert.deepEqual(projectRoots(args), ["first", "second"].map(absolute));
	const { argv } = await recordArgs(args);
	const values = key => argv.flatMap((arg, i) => arg === key ? [argv[i + 1]] : []);
	assert.deepEqual(values("--roots"), [`${absolute("first")};${absolute("second")}`]);
	assert.deepEqual(values("--animations"), ["one", "two", "three"].map(absolute));
	assert.deepEqual(values("--snapshot"), ["a.rbxl", "b.rbxl"].map(absolute));
	assert.deepEqual(values("--frame-times"), [absolute("clock.json")]);
	assert.deepEqual(values("--profile-out"), [absolute("stats")]);
	for (const [key, value] of Object.entries({ device: "phone", viewport: "768x432", "run-context": "loopback", physics: "off", streaming: "128", "profile-counters": "cycles" })) {
		assert.deepEqual(values(`--${key}`), [value]);
	}
	assert.ok(argv.includes("--receive-buffer"));
	assert.ok(!argv.includes("--scale") && !argv.includes("--unrelated"));
});

test("invalid recording controls fail before the harness runs", async () => {
	for (const option of ["--physics=maybe", "--streaming=abc", "--receive-buffer=false", "--receive-buffer"]) {
		await assert.rejects(async () => record(parseArgs([option])), error => error instanceof UsageError && error.message.includes(option.split("=")[0]));
	}
});
