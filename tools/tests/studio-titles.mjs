// What finds a Studio by its window title takes none when several have it: another one can be the Studio somebody works in. Two stand-ins (a small
// program under a name nobody else's process has) show a window with one title on the launcher's own desktop, where nobody sees it.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { STUDIO_DESKTOP, captureViewport, studioToGuard } from "../../cli/studio.mjs";

// Which one the foreground guard watches (nothing is started or looked up here)
const listed = (...pids) => () => pids.map(pid => ({ pid }));
const never = () => assert.fail("one Studio needs no proof: the user named it");
assert.deepEqual(studioToGuard([], never), { pid: null, why: "no Studio process found to guard" });
assert.deepEqual(studioToGuard([7], never), { pid: 7 });
assert.deepEqual(studioToGuard([7, 8, 9], listed(8, 20)), { pid: 8 });
for (const [own, why] of [[[], /processes 7, 8.*none of them was started/], [[20], /none of them was started/], [[7, 8], /more than one of them was started/]]) {
	const guard = studioToGuard([7, 8], listed(...own));
	assert.equal(guard.pid, null);
	assert.match(guard.why, /^NOT GUARDED/);
	assert.match(guard.why, why);
}

if (process.platform !== "win32") {
	console.log("studio-titles: passed (the windows are Windows only)");
	process.exit(0);
}
const tools = fileURLToPath(new URL("..", import.meta.url));
const directory = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-titles-"));
const flag = path.join(directory, "flag");
const actions = path.join(directory, "actions.json");
const name = `r-interface-titles-${process.pid}-${Date.now().toString(36)}`;
const exe = path.join(directory, `${name}.exe`);
fs.writeFileSync(flag, "");
fs.writeFileSync(actions, "[]");
const env = { ...process.env, STAND_IN_FLAG: flag, STAND_IN_EXE: exe, STAND_IN_TITLE: `${name} - Roblox Studio` };
const script = (file, ...args) => {
	const { status, stdout, stderr } = spawnSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", path.join(tools, file), ...args], { encoding: "utf8", windowsHide: true, env, timeout: 120000 });
	return { status, output: `${stdout}${stderr}` };
};
const until = async (met, what) => {
	// (counted in looks, two minutes of them at least: only one that never comes takes them all)
	for (let looks = 1; !met(); await new Promise(resolve => setTimeout(resolve, 50))) assert(++looks <= 2400, `looked 2400 times for ${what}`);
};
// Each stand-in writes its window's size down; the file goes when it ends, which it does by itself once the flag or its own flag is gone
const size = pid => {
	try {
		return fs.readFileSync(`${flag}.${pid}`, "utf8");
	} catch {
		return "";
	}
};
const show = async () => {
	const { status, output } = script("studio/launch.ps1", "-Exe", exe, "-Desktop", STUDIO_DESKTOP);
	assert.equal(status, 0, output);
	const pid = Number(/pid=(\d+)/.exec(output)[1]);
	pids.push(pid);
	await until(() => size(pid), "the window");
	return pid;
};
const pids = [];
try {
	const source = `using System; using System.Diagnostics; using System.IO; using System.Windows.Forms;
public static class StandIn { public static void Main() {
	string flag = Environment.GetEnvironmentVariable("STAND_IN_FLAG"), own = flag + "." + Process.GetCurrentProcess().Id; DateTime end = DateTime.UtcNow.AddMinutes(10);
	Form form = new Form(); form.Text = Environment.GetEnvironmentVariable("STAND_IN_TITLE"); form.Width = 500; form.Height = 300;
	Timer timer = new Timer(); timer.Interval = 50; string last = "";
	timer.Tick += delegate {
		string size = form.Width + "x" + form.Height;
		if (size != last) try { File.WriteAllText(own, size); last = size; } catch (IOException) { }
		if (!File.Exists(flag) || File.Exists(own + ".end") || DateTime.UtcNow > end) form.Close();
	};
	timer.Start(); form.ShowDialog(); File.Delete(own);
} }`;
	const built = spawnSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", "Add-Type -TypeDefinition $env:STAND_IN_SOURCE -ReferencedAssemblies System.Windows.Forms, System.Drawing -OutputAssembly $env:STAND_IN_EXE -OutputType WindowsApplication"], { encoding: "utf8", windowsHide: true, env: { ...env, STAND_IN_SOURCE: source } });
	assert(fs.existsSync(exe), built.stderr || built.stdout);

	const a = await show();
	const b = await show();
	const start = size(a);
	assert.equal(size(b), start);
	const grow = (...args) => script("wincap/resize.ps1", "-Title", name, "-DeltaWidth", "60", "-DeltaHeight", "60", ...args);

	// Two have the title: nothing is resized, photographed or clicked, and the message names both
	const both = new RegExp(`several Studios have '${name}'.*processes ${[a, b].sort((x, y) => x - y).join(", ")}\\)`);
	for (const [what, { status, output }] of [
		["resize", grow()],
		["capture", script("wincap/capture.ps1", "-Title", name, "-Width", "300", "-Height", "200", "-Out", path.join(directory, "shot.png"))],
		["mouse messages", script("interaction/post.ps1", "-Title", name, "-Width", "300", "-Height", "200", "-Actions", "[]")],
		["a series", script("interaction/series.ps1", "-Title", name, "-Width", "300", "-Height", "200", "-ActionsFile", actions, "-Count", "1", "-IntervalMs", "1", "-Crop", "0,0,1,1", "-OutPrefix", path.join(directory, "frame-"))],
	]) {
		assert.equal(status, 2, `${what}: ${output}`);
		assert.match(output, both, what);
	}
	assert.throws(() => captureViewport(name, 300, 200, path.join(directory, "shot.png")), both);
	assert.deepEqual([size(a), size(b)], [start, start]);
	assert(!fs.existsSync(path.join(directory, "shot.png")));

	// With the process named, its window and no other
	const grown = grow("-ProcessId", String(b));
	assert.equal(grown.status, 0, grown.output);
	await until(() => size(b) !== start, "the window to grow");
	assert.equal(size(a), start);

	// Only one left: the title is enough, as before
	fs.writeFileSync(`${flag}.${b}.end`, "");
	await until(() => !size(b), "the second window to close");
	const alone = grow();
	assert.equal(alone.status, 0, alone.output);
	await until(() => size(a) !== start, "the only window to grow");
	assert.equal(grow("-ProcessId", String(process.pid)).status, 1);
	console.log("studio-titles: passed");
} finally {
	fs.rmSync(flag, { force: true }); // (the stand-ins end by themselves)
	await until(() => !pids.some(size), "the stand-ins to end");
	fs.rmSync(directory, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 }); // (Windows can hold a program's file a moment longer than the program)
}
