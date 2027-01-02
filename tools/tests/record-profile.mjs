import assert from "node:assert/strict";
import childProcess, { execFileSync } from "node:child_process";
import { EventEmitter } from "node:events";
import { syncBuiltinESMExports } from "node:module";
import { PassThrough } from "node:stream";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { UsageError } from "../../cli/actions.mjs";
import { parseArgs, profileArgs, projectRoots, record, recordArgs, render, renderNative, resolveViewport, runtimeArgs, sequence, sequenceFrames } from "../../cli/r-interface.mjs";

test("native JSON and failure messages preserve split UTF-8 characters", async t => {
	const spawn = t.mock.method(childProcess, "spawn", executable => {
		const child = Object.assign(new EventEmitter(), { stdout: new PassThrough(), stderr: new PassThrough() });
		const ok = executable === "ok";
		setImmediate(() => {
			const stream = ok ? child.stdout : child.stderr;
			const bytes = Buffer.from(ok ? '{"name":"雪"}' : "error 雪");
			const split = bytes.indexOf("雪") + 1;
			stream.write(bytes.subarray(0, split));
			stream.end(bytes.subarray(split));
			child.emit("close", ok ? 0 : 1);
		});
		return child;
	});
	syncBuiltinESMExports();
	try {
		const run = executable => renderNative([], ".", { executable });
		assert.deepEqual(await run("ok"), { name: "雪" });
		await assert.rejects(run("fail"), /error 雪/);
	} finally {
		spawn.mock.restore();
		syncBuiltinESMExports();
	}
});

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
		"seconds", "fps", "script-timeout", "profile-out", "profile-counters", "scale", "physics", "animations", "streaming", "frame-times"]) {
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

test("profile options with missing values cannot silently fall back to defaults", () => {
	for (const command of ["record", "render", "sequence"]) {
		for (const name of ["profile-top", "profile-phase", "profile-alloc-step"]) {
			const flag = "--" + name;
			for (const tail of [[flag], [flag, flag, "1"], [flag + "="], [flag, " "]]) {
				assert.throws(() => parseArgs([command, "--profile", "work,alloc", ...tail]), error => error instanceof UsageError && error.message.includes(flag));
			}
		}
		const args = parseArgs([command, "--profile=work,alloc", "--profile-top=7", "--profile-phase", "steady", "--profile-alloc-step=64"]);
		assert.deepEqual(profileArgs(args), ["--profile", "work,alloc", "--profile-top", "7", "--profile-phase", "steady", "--profile-alloc-step", "64"]);
	}
});

test("scale must be finite and positive, even without a physical viewport", () => {
	for (const scale of ["0", "-1", "abc", "Infinity", true]) {
		assert.throws(() => resolveViewport({ scale }), error => error instanceof UsageError && error.message.includes("--scale"));
		assert.throws(() => parseArgs(["render", `--scale=${scale}`, "--scale", "1"]), /--scale/);
	}
	assert.equal(resolveViewport({ viewport: "960x540@physical" }), "640x360");
});

test("render forwards a script limit, including zero", () => {
	for (const value of ["0", "0.05"]) {
		const argv = runtimeArgs(parseArgs(["render", "--script-timeout", value]));
		assert.equal(argv[argv.indexOf("--script-timeout") + 1], value);
	}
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

test("record help explains place boot, scale and unsupported options", () => {
	const help = execFileSync(process.execPath, ["cli/r-interface.mjs", "record", "--help"], { encoding: "utf8", windowsHide: true });
	assert.match(help, /Omit --harness only with --run-context loopback in play mode/);
	assert.match(help, /--scale/);
	assert.match(help, /--identity/);
});

test("record boots the place without a harness in default and explicit loopback play", async () => {
	for (const mode of [[], ["--mode", "play"]]) {
		const { argv } = await recordArgs(parseArgs(["record", "--roots", "tools/tests/oracle-root", "--run-context=loopback", ...mode]));
		assert.ok(!argv.includes("--harness"));
		assert.equal(argv[argv.indexOf("--run-context") + 1], "loopback");
		assert.equal(argv.includes("--mode"), mode.length > 0);
		if (mode.length) assert.equal(argv[argv.indexOf("--mode") + 1], "play");
		assert.ok(!argv.includes("--scale"));
		assert.ok(argv[argv.indexOf("--out") + 1].endsWith(path.join("record", "loopback")));
	}
});

test("record only accepts an omitted harness for loopback play", async () => {
	for (const options of [[], ["--mode=play"], ["--run-context=loopback", "--mode=edit"],
		["--run-context=loopback", "--harness"], ["--run-context=loopback", "--harness="]]) {
		await assert.rejects(recordArgs(parseArgs(["record", ...options])), error => error instanceof UsageError && error.message.includes("--harness"));
	}
	await assert.rejects(recordArgs(parseArgs(["record", "--run-context=loopback", "--harness=missing-harness.luau"])), /does not exist/);
});

for (const option of ["client-quality", "device-profile", "device-input", "resolution", "quality-level",
	"render-quality-level", "client-fps", "frame-budget-hz", "memory-warning-mb", "identity"]) {
	test(`record rejects --${option} instead of ignoring it`, async () => {
		for (const words of [[`--${option}`, "8"], [`--${option}=8`]]) {
			const args = parseArgs(["record", "--roots", "tools/tests/oracle-root", "--harness", "examples/trade/trade.harness.luau", ...words]);
			await assert.rejects(recordArgs(args), error => error instanceof UsageError && error.message.includes(`record does not accept --${option}`));
		}
	});
}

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
	for (const [key, value] of Object.entries({ device: "phone", viewport: "768x432", scale: "1.25", "run-context": "loopback", physics: "off", streaming: "128", "profile-counters": "cycles" })) {
		assert.deepEqual(values(`--${key}`), [value]);
	}
	assert.ok(argv.includes("--receive-buffer"));
	assert.ok(!argv.includes("--unrelated"));
});

test("invalid recording controls fail before the harness runs", async () => {
	for (const option of ["--physics=maybe", "--streaming=abc", "--receive-buffer=false", "--receive-buffer"]) {
		await assert.rejects(async () => record(parseArgs([option])), error => error instanceof UsageError && error.message.includes(option.split("=")[0]));
	}
});
