// tools/studio/launch.mjs closes only a Studio it started itself. A stand-in plays Studio: a small program under a name nobody else's process has,
// that shows nothing and ends by itself when its flag file goes. Whom a close would end is asked with killOwn's `record`, which touches nothing;
// one real end, of a stand-in, comes last and only after that answer was right.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { killOwn } from "../studio/own-process.mjs";
import { closeLaunched, stillRunning } from "../studio/launched.mjs";

if (process.platform !== "win32") {
	console.log("studio-launcher: skipped (Windows only)");
	process.exit(0);
}
const LAUNCH = fileURLToPath(new URL("../studio/launch.mjs", import.meta.url));
const directory = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-launcher-"));
const flag = path.join(directory, "flag");
const place = path.join(directory, "launcher-test.rbxl");
const exe = path.join(directory, `r-interface-stand-in-${process.pid}-${Date.now().toString(36)}.exe`);
fs.writeFileSync(flag, "");
fs.writeFileSync(place, "");
// (its own temp folder: the launcher's list there is this test's)
const env = { ...process.env, TEMP: directory, TMP: directory, STAND_IN_FLAG: flag, STAND_IN_EXE: exe };
const list = path.join(directory, "r-interface", "studios.json");
const launcher = (...args) => {
	const { status, stdout, stderr } = spawnSync(process.execPath, [LAUNCH, ...args], { encoding: "utf8", windowsHide: true, env, timeout: 120000 });
	return { status, output: `${stdout}${stderr}` };
};
const start = (...args) => {
	const { status, output } = launcher("--place", place, "--exe", exe, "--user-desktop", "--guard-seconds", "0.1", ...args);
	assert.equal(status, 0, output);
	return output;
};
const written = () => JSON.parse(fs.readFileSync(list, "utf8"));
const alive = pid => {
	try {
		process.kill(pid, 0); // (signal 0 only asks)
		return true;
	} catch {
		return false;
	}
};
const until = async (met, what) => {
	for (const end = Date.now() + 20000; !met(); await new Promise(resolve => setTimeout(resolve, 50))) assert(Date.now() < end, `waited 20 s for ${what}`);
};
const pids = [];
try {
	const source = `using System; using System.IO; using System.Threading;
public static class StandIn { public static void Main() {
	string flag = Environment.GetEnvironmentVariable("STAND_IN_FLAG"); DateTime end = DateTime.UtcNow.AddMinutes(3);
	while (File.Exists(flag) && DateTime.UtcNow < end) Thread.Sleep(50);
} }`;
	const built = spawnSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", "Add-Type -TypeDefinition $env:STAND_IN_SOURCE -OutputAssembly $env:STAND_IN_EXE -OutputType WindowsApplication"], { encoding: "utf8", windowsHide: true, env: { ...env, STAND_IN_SOURCE: source } });
	assert(fs.existsSync(exe), built.stderr || built.stdout);

	// A launch writes down the number, the start time and the program, as Windows has them
	start();
	const [first] = written();
	pids.push(first.pid);
	const seen = killOwn([{ pid: first.pid, created: null, exe: null }], { record: true });
	assert.deepEqual([seen.ended.map(p => p.pid), seen.skipped], [[first.pid], []]);
	assert.equal(first.exe.toLowerCase(), seen.ended[0].exe.toLowerCase());
	assert(Math.abs(Date.parse(first.created) - Date.parse(seen.ended[0].started)) <= 1, `${first.created} against ${seen.ended[0].started}`);

	// One that still runs is used again; --new starts another
	assert.match(start(), new RegExp(`reusing Studio .*pid ${first.pid} `));
	assert.equal(written().length, 1);
	start("--new");
	const second = written().find(studio => studio.pid !== first.pid);
	pids.push(second.pid);
	// The same program, started by somebody else
	const stranger = spawn(exe, [], { env, stdio: "ignore", windowsHide: true });
	pids.push(stranger.pid);

	// Whom would a close end? Nothing is touched here
	let asked = 0;
	const ask = (pid, studios) => {
		let would = null;
		const result = closeLaunched(pid, studios, targets => (asked++, would = killOwn(targets, { record: true })));
		return { ...result, would: would?.ended.map(p => p.pid) ?? null };
	};
	const studios = written();
	const later = new Date(Date.parse(first.created) - 60000).toISOString();
	const changed = change => studios.map(studio => studio === studios[0] ? { ...studio, ...change } : studio);
	const right = ask(first.pid, studios);
	assert.deepEqual([right.ok, right.would, right.studios], [true, [first.pid], [studios[1]]]);
	assert.equal(asked, 1);
	for (const [what, pid, given, why, asks] of [
		["a number the launcher didn't start", stranger.pid, studios, /isn't on its list/, 1],
		["no number", NaN, studios, /isn't on its list/, 1],
		["a list from before the start time was written down", first.pid, changed({ created: undefined }), /start time wasn't written down/, 1],
		["the number is another process's now", first.pid, changed({ created: later }), /another process's now/, 2],
		["the number is another program's now", first.pid, changed({ exe: process.execPath }), /another program's now/, 3],
	]) {
		const { ok, message, would, studios: rest } = ask(pid, given);
		assert.equal(ok, false, what);
		assert.match(message, why, what);
		assert.match(message, /left alone/, what);
		assert.deepEqual([would ?? [], rest, asked], [[], given, asks], what);
	}
	// What counts as still running, for --list and for using one again
	assert.deepEqual(stillRunning(studios), studios);
	assert.deepEqual(stillRunning(changed({ created: later })), [studios[1]]);
	assert.deepEqual(stillRunning(changed({ created: undefined })), [studios[1]]);
	assert.deepEqual(stillRunning([]), []);

	// The commands, on the stand-ins: a stranger's number is refused, the launcher's own is closed, the others live on
	const refused = launcher("--close", String(stranger.pid));
	assert.equal(refused.status, 1, refused.output);
	assert.match(refused.output, /left alone/);
	const closed = launcher("--close", String(first.pid));
	assert.equal(closed.status, 0, closed.output);
	assert.match(closed.output, new RegExp(`stopped Studio ${first.pid}`));
	await until(() => !alive(first.pid), "the closed one to be gone");
	assert(alive(second.pid) && alive(stranger.pid), "the others live on");
	assert.deepEqual(written(), [second]);
	assert.match(launcher("--list").output, new RegExp(`^pid ${second.pid} .*\\s*$`));
	console.log("studio-launcher: passed");
} finally {
	fs.rmSync(flag, { force: true }); // (what is left ends by itself)
	await until(() => !pids.some(alive), "the stand-ins to end");
	fs.rmSync(directory, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 }); // (Windows can hold a program's file a moment longer than the program)
}
