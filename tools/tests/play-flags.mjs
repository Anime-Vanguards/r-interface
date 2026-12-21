// r-interface play's flags (docs/play.md "Flags and replays"): a headless run of the Play category's playground walks, takes a
// screenshot and runs an eval, then flags the moment; the bundle holds what docs/play.md lists, and `r-interface play --replay`
// of it draws the bundle's screenshot again, pixel for pixel.
//
// Needs a GPU (the world is drawn by r-object): the merge train's selftest runs it, public CI (no GPU) does not.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const ENGINE = process.env.R_INTERFACE_BIN;
const PLACE = "tools/play/places/playground.rbxlx";

function session(argv) {
	const child = spawn(ENGINE, ["play", ...argv], { cwd: ROOT, stdio: ["pipe", "pipe", "pipe"], windowsHide: true });
	let buffer = "", stderr = "";
	const waiting = [];
	child.stderr.on("data", (chunk) => { stderr = (stderr + chunk).slice(-4000); });
	child.stdout.on("data", (chunk) => {
		buffer += chunk;
		let at;
		while ((at = buffer.indexOf("\n")) >= 0) {
			const line = buffer.slice(0, at).trim();
			buffer = buffer.slice(at + 1);
			if (line.startsWith("@@R-INTERFACE ")) waiting.shift()?.resolve(JSON.parse(line.slice("@@R-INTERFACE ".length)));
		}
	});
	const exited = new Promise((done) => child.once("close", done));
	exited.then((code) => { for (const waiter of waiting.splice(0)) waiter.reject(new Error(`r-interface play exited (${code}): ${stderr.trim().split("\n").at(-1)}`)); });
	const next = () => new Promise((resolve, reject) => waiting.push({ resolve, reject }));
	return {
		ready: next(),
		send(command) {
			const reply = next();
			child.stdin.write(`${JSON.stringify(command)}\n`);
			return reply;
		},
		async close() {
			child.stdin.write('{"cmd":"quit"}\n');
			child.stdin.end();
			const timer = setTimeout(() => child.kill(), 20_000);
			await exited;
			clearTimeout(timer);
		},
	};
}

// A replay has no output reader until ready, even across several trims of the engine's list.
async function checkOutput(scratch) {
	const tree = { $className: "DataModel", ServerScriptService: { $className: "ServerScriptService", Start: { $path: "Start.server.luau" } } };
	writeFileSync(path.join(scratch, "default.project.json"), JSON.stringify({ name: "Output", tree }));
	writeFileSync(path.join(scratch, "Start.server.luau"), 'for i = 1, 5001 do print("line " .. i) end');
	const flag = path.join(scratch, "output-flag");
	const run = session([scratch, "--headless", "--offline", "--viewport", "64x64", "--out", path.join(scratch, "output")]);
	const print = async (first, last) => {
		const reply = await run.send({ cmd: "eval", source: `for i = ${first}, ${last} do print("line " .. i) end` });
		assert.equal(reply.status, "ok");
		assert.equal(reply.output, undefined);
	};
	const check = ({ output }, first, last, skipped) => {
		assert.equal(output?.skipped, skipped);
		assert.equal(output.lines.length, last - first + 1);
		for (const [i, line] of output.lines.entries()) assert.equal(line.message, `line ${first + i}`);
	};
	try {
		check(await run.ready, 2, 5001, 1);
		await print(5002, 10001);
		check(await run.send({ cmd: "step" }), 5002, 10001, 0);
		await print(10002, 15002);
		check(await run.send({ cmd: "frame" }), 10003, 15002, 1);
		await print(15003, 25005);
		await print(25006, 25008);
		check(await run.send({ cmd: "step", frames: 2 }), 20009, 25008, 5006);
		assert.equal((await run.send({ cmd: "flag", dir: flag })).type, "flag");
		await print(25009, 25009);
		check(await run.send({ cmd: "step" }), 25009, 25009, 0);
		assert.equal((await run.send({ cmd: "frame" })).output, undefined);
	} finally {
		await run.close();
	}
	const replay = session(["--replay", flag, "--session", "--out", path.join(scratch, "output-replay")]);
	try {
		const ready = await replay.ready;
		assert.equal(ready.type, "ready");
		check(ready, 20009, 25008, 20008);
		assert.equal((await replay.send({ cmd: "step" })).output, undefined);
	} finally {
		await replay.close();
	}
}

if (!ENGINE || !existsSync(ENGINE)) {
	console.log("play-flags: no R_INTERFACE_BIN to run; skipped");
	process.exit(0);
}
const scratch = mkdtempSync(path.join(os.tmpdir(), "r-interface-play-flags-"));
try {
	const flag = path.join(scratch, "flag");
	const run = session([PLACE, "--headless", "--session", "--fps", "60", "--viewport", "640x360", "--offline", "--out", path.join(scratch, "run")]);
	const ready = await run.ready;
	assert.equal(ready.type, "ready", JSON.stringify(ready));
	if (!ready.features?.includes("flag")) {
		console.log("play-flags: this r-interface has no flags; skipped");
		await run.close();
		process.exit(0);
	}
	await run.send({ cmd: "step", frames: 30 });
	await run.send({ cmd: "step", frames: 40, events: [{ type: "key", key: "W", down: true }] });
	// (a screenshot mid-run draws the world there, and an eval changes the place: the replay does both where the run did)
	assert.equal((await run.send({ cmd: "screenshot", file: path.join(scratch, "run", "mid.png") })).type, "screenshot");
	assert.equal((await run.send({ cmd: "eval", side: "server", source: "local part = Instance.new('Part') part.Name = 'Flagged' part.Size = Vector3.new(4, 12, 4) part.Anchored = true part.Position = Vector3.new(0, 8, -12) part.Parent = workspace return part.Name" })).status, "ok");
	await run.send({ cmd: "step", frames: 30, events: [{ type: "key", key: "W", down: false }] });
	const saved = await run.send({ cmd: "flag", note: "selftest", dir: flag });
	await run.close();
	assert.equal(saved.type, "flag", JSON.stringify(saved));
	assert.equal(saved.moment.frame, 100);
	for (const file of ["bundle.json", "screenshot.png", "inputs.jsonl", "timings.json", "output.json", "note.txt", "recording/scene.rbxm", "recording/playback.json"]) {
		assert.ok(existsSync(path.join(flag, file)), `the bundle has no ${file}`);
	}
	assert.equal(readFileSync(path.join(flag, "note.txt"), "utf8"), "selftest");
	const log = readFileSync(path.join(flag, "inputs.jsonl"), "utf8").trim().split("\n").map((line) => JSON.parse(line));
	assert.equal(log.length, 100);
	assert.ok(log[69].drawn && log[99].drawn && !log[50].drawn, "the frames the run drew");
	assert.ok(log[70].evals?.length === 1 && log[30].events?.length === 1, "the eval and the key where they went in");
	assert.equal(JSON.parse(readFileSync(path.join(flag, "timings.json"), "utf8")).length, 100);

	const replay = spawnSync(ENGINE, ["play", "--replay", flag, "--out", path.join(scratch, "replay")], { cwd: ROOT, encoding: "utf8", windowsHide: true, timeout: 110_000 });
	assert.equal(replay.status, 0, replay.stderr);
	const replayed = JSON.parse(readFileSync(path.join(scratch, "replay", "replay.json"), "utf8"));
	assert.equal(replayed.frame, 100);
	assert.ok(replayed.same, `the replay differs from the bundle's screenshot: ${replayed.differing} pixels, up to ${replayed.max_delta ?? replayed.maxDelta}`);
	console.log(`play-flags: a bundle of frame 100 saved and replayed to the same frame (${replayed.time.toFixed(3)} s)`);
	await checkOutput(scratch);
} finally {
	rmSync(scratch, { recursive: true, force: true });
}
