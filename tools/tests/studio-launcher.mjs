// tools/studio/launch.mjs closes only a Studio it started itself. A stand-in plays Studio: a small program under a name nobody else's process has,
// that shows nothing and ends by itself when its flag file goes. Whom a close would end is asked with killOwn's `record`, which touches nothing;
// the real ends, of stand-ins, come last and only after that answer was right.
import assert from "node:assert/strict";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { spawn, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { killOwn } from "../studio/own-process.mjs";
import { anothers, closeLaunched, stillRunning } from "../studio/launched.mjs";
import { pickStudio } from "../../cli/studio.mjs";

// Which of the open Studios a name means: never just the first of several
{
	const studios = [{ id: "1", name: "board.rbxl (placeId: 0)" }, { id: "2", name: "my-board.rbxl (placeId: 0)" }, { id: "3" }, { id: "4", name: "touch.rbxl - Roblox Studio" }];
	const pick = (query, from = studios) => pickStudio(from, query).id;
	assert.deepEqual([pick("2"), pick("board.rbxl"), pick("my-board"), pick("touch")], ["2", "1", "2", "4"]);
	assert.throws(() => pick("board"), /2 Studio instances match "board": name one by its id \(1 board.rbxl \(placeId: 0\), 2 /);
	assert.throws(() => pick("board.rbxl", [studios[0], { ...studios[0], id: "5" }]), /2 Studio instances match/);
	assert.throws(() => pick("nothing"), /no Studio instance matches "nothing" \(open: .*\(opening\)/);
}

// tools/studio-mcp.cjs follows the same rule, and runs nothing in either of two
{
	const ran = [], studios = [{ id: "1", name: "board.rbxl (placeId: 0)" }, { id: "2", name: "my-board.rbxl (placeId: 0)" }];
	const bridge = net.createServer(socket => {
		socket.on("error", () => {});
		let text = "";
		socket.on("data", data => {
			text += data;
			for (let end; (end = text.indexOf("\n")) >= 0; text = text.slice(end + 1)) {
				const { id, method, params } = JSON.parse(text.slice(0, end));
				if (id === undefined) continue;
				if (method === "tools/call" && params.name !== "list_roblox_studios") ran.push(params.arguments.studio_id);
				const answer = method !== "tools/call" ? {} : { content: [{ type: "text", text: params.name === "list_roblox_studios" ? JSON.stringify({ studios }) : "ran" }] };
				socket.write(`${JSON.stringify({ jsonrpc: "2.0", id, result: answer })}\n`);
			}
		});
	});
	await new Promise(resolve => bridge.listen(0, "127.0.0.1", resolve));
	const { port } = bridge.address();
	const luau = name => new Promise(resolve => {
		const child = spawn(process.execPath, [fileURLToPath(new URL("../studio-mcp.cjs", import.meta.url)), "luau", fileURLToPath(import.meta.url), "--studio", name], {
			env: { ...process.env, R_INTERFACE_STUDIO_MCP_PORT: String(port) }, stdio: ["ignore", "pipe", "pipe"], windowsHide: true,
		});
		let output = "";
		for (const stream of [child.stdout, child.stderr]) stream.on("data", data => { output += data; });
		child.on("close", code => resolve({ code, output }));
	});
	const two = await luau("board"), one = await luau("my-board");
	bridge.close();
	assert.notEqual(two.code, 0);
	assert.match(two.output, /2 Studio instances match "board"/);
	assert.equal(one.code, 0, one.output);
	assert.deepEqual(ran, ["2"]);
}

// A bridge that hangs up in the middle of a call is said to have, at once: not a timeout two (or five) minutes later
{
	const bridge = net.createServer(socket => {
		socket.on("error", () => {});
		let text = "";
		socket.on("data", data => {
			text += data;
			for (let end; (end = text.indexOf("\n")) >= 0; text = text.slice(end + 1)) {
				const { id, method } = JSON.parse(text.slice(0, end));
				if (method === "tools/call") socket.end();
				else if (id !== undefined) socket.write(`${JSON.stringify({ jsonrpc: "2.0", id, result: {} })}\n`);
			}
		});
	});
	await new Promise(resolve => bridge.listen(0, "127.0.0.1", resolve));
	const port = String(bridge.address().port);
	const ask = args => new Promise(resolve => {
		// (stopped well before either limit)
		const child = spawn(process.execPath, args, { env: { ...process.env, R_INTERFACE_STUDIO_MCP_PORT: port }, stdio: ["ignore", "pipe", "pipe"], windowsHide: true, timeout: 100000 });
		let output = "";
		for (const stream of [child.stdout, child.stderr]) stream.on("data", data => { output += data; });
		child.on("close", code => resolve({ code, output }));
	});
	const library = new URL("../../cli/studio.mjs", import.meta.url).href;
	const [tool, cli] = await Promise.all([
		ask([fileURLToPath(new URL("../studio-mcp.cjs", import.meta.url)), "call", "get_studio_state", "{}"]),
		ask(["--input-type=module", "-e", `import { listStudios } from ${JSON.stringify(library)}; await listStudios();`]),
	]);
	bridge.close();
	for (const { code, output } of [tool, cli]) {
		assert.ok(code > 0, output);
		assert.match(output, /the Studio MCP bridge closed the connection \(tools\/call\)/);
	}
}

// tools/studio-lock.mjs hands the command its arguments as they are: only a `--` before the command is its own
{
	const state = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-lock-args-"));
	const script = path.join(state, "args.cjs");
	fs.writeFileSync(script, "console.log(JSON.stringify(process.argv.slice(2)));");
	const locked = (...args) => spawnSync(process.execPath, [fileURLToPath(new URL("../studio-lock.mjs", import.meta.url)), ...args], { encoding: "utf8", windowsHide: true, env: { ...process.env, R_INTERFACE_STATE_DIR: state, R_INTERFACE_STUDIO_LOCK: path.join(state, "lock") } });
	for (const before of [[], ["--"]]) {
		const { stdout, stderr } = locked(...before, "node", script, "a", "--", "b", "--");
		assert.equal(stdout.trim(), '["a","--","b","--"]', stderr);
	}
	fs.rmSync(state, { recursive: true, force: true });
}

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
// (and no Studio MCP bridge: nothing listens on port 9)
const env = {
	...process.env,
	TEMP: directory,
	TMP: directory,
	R_INTERFACE_STUDIO_MCP_PORT: "9",
	STAND_IN_FLAG: flag,
	STAND_IN_EXE: exe,
};
const list = path.join(directory, "r-interface", "studios.json");
const launcherAs = (standIn, ...args) => {
	const { status, stdout, stderr } = spawnSync(process.execPath, [LAUNCH, ...args], { encoding: "utf8", windowsHide: true, env: { ...env, ...standIn }, timeout: 120000 });
	return { status, output: `${stdout}${stderr}` };
};
const launcher = (...args) => launcherAs({}, ...args);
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
	// (counted in looks, two minutes of them at least: only one that never comes takes them all)
	for (let looks = 1; !met(); await new Promise(resolve => setTimeout(resolve, 50))) assert(++looks <= 2400, `looked 2400 times for ${what}`);
};
const pids = [];
try {
	// STAND_IN_HANDS_OVER=n: starts itself again with n - 1 and ends; at 0 it only ends. STAND_IN_WINDOW: shows one
	const source = `using System; using System.Diagnostics; using System.IO; using System.Threading; using System.Windows.Forms;
public static class StandIn { public static void Main() {
	string flag = Environment.GetEnvironmentVariable("STAND_IN_FLAG"), over = Environment.GetEnvironmentVariable("STAND_IN_HANDS_OVER"); DateTime end = DateTime.UtcNow.AddMinutes(10);
	if (over == "0") return;
	if (!String.IsNullOrEmpty(over)) {
		ProcessStartInfo next = new ProcessStartInfo(Environment.GetEnvironmentVariable("STAND_IN_EXE")); next.UseShellExecute = false;
		next.EnvironmentVariables["STAND_IN_HANDS_OVER"] = over == "1" ? "" : (int.Parse(over) - 1).ToString();
		Process.Start(next); Thread.Sleep(300); return;
	}
	Form form = null;
	if (Environment.GetEnvironmentVariable("STAND_IN_WINDOW") == "1") { form = new Form(); form.Show(); }
	while (File.Exists(flag) && DateTime.UtcNow < end) { if (form != null) Application.DoEvents(); Thread.Sleep(50); }
} }`;
	const built = spawnSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", "Add-Type -TypeDefinition $env:STAND_IN_SOURCE -ReferencedAssemblies System.Windows.Forms, System.Drawing -OutputAssembly $env:STAND_IN_EXE -OutputType WindowsApplication"], { encoding: "utf8", windowsHide: true, env: { ...env, STAND_IN_SOURCE: source } });
	assert(fs.existsSync(exe), built.stderr || built.stdout);

	// A launch writes down the number, the start time and the program, as Windows has them
	start();
	const [first] = written();
	pids.push(first.pid);
	// (the program has no name there until its first thread ran, which a busy PC may put off)
	let seen;
	await until(() => (seen = killOwn([{ pid: first.pid, created: null, exe: null }], { record: true })).ended[0]?.exe !== null, "the stand-in's first turn");
	assert.deepEqual([seen.ended.map(p => p.pid), seen.skipped], [[first.pid], []]);
	assert.equal(first.exe.toLowerCase(), seen.ended[0].exe.toLowerCase());
	assert(Math.abs(Date.parse(first.created) - Date.parse(seen.ended[0].started)) <= 1, `${first.created} against ${seen.ended[0].started}`);

	// The program's path is known before the process has run at all: here one that is held before its first instruction
	{
		const script = `Add-Type -Path $env:STUDIO_LAUNCH -ReferencedAssemblies System.Windows.Forms, System.Drawing
Add-Type -Namespace Test -Name Native -MemberDefinition '[DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] public static extern bool CreateProcessW(string app, IntPtr line, IntPtr pa, IntPtr ta, bool inherit, uint flags, IntPtr env, string dir, byte[] startup, IntPtr[] made);
[DllImport("kernel32.dll")] public static extern bool TerminateProcess(IntPtr process, uint code);'
$startup = New-Object byte[] 104; $startup[0] = 104; $made = New-Object IntPtr[] 3
if (-not [Test.Native]::CreateProcessW($env:STAND_IN_EXE, [IntPtr]::Zero, [IntPtr]::Zero, [IntPtr]::Zero, $false, 4, [IntPtr]::Zero, [NullString]::Value, $startup, $made)) { throw "not started" }
try { [StudioLaunch]::ProgramOf([int]($made[2].ToInt64() -band 0xffffffffL), "its image") } finally { [void][Test.Native]::TerminateProcess($made[0], 0) }
[StudioLaunch]::ProgramOf([int]$env:RUNS, "its image")`;
		const read = spawnSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script], { encoding: "utf8", windowsHide: true, env: { ...env, STUDIO_LAUNCH: fileURLToPath(new URL("../studio/StudioLaunch.cs", import.meta.url)), RUNS: String(first.pid) } });
		assert.deepEqual(read.stdout.trim().split(/\r?\n/).map(line => line.toLowerCase()), ["its image", exe.toLowerCase()], read.stderr);
	}

	// A launched Studio outlives the job its launcher ran in, also one it has to ask to leave; in one that lets nothing go it starts all the same
	for (const [what, limits, lives] of [["a job that lets go", 0x2800, true], ["a job that lets nothing go", 0x2000, false]]) {
		// (0x2000: what is in the job ends with its last handle, here this PowerShell's; 0x800: a process may ask to be outside)
		const script = `Add-Type -Namespace Test -Name Job -MemberDefinition '[DllImport("kernel32.dll")] public static extern IntPtr CreateJobObjectW(IntPtr security, IntPtr name);
[DllImport("kernel32.dll")] public static extern bool SetInformationJobObject(IntPtr job, int kind, byte[] info, int size);
[DllImport("kernel32.dll")] public static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);'
$job = [Test.Job]::CreateJobObjectW([IntPtr]::Zero, [IntPtr]::Zero); $limits = New-Object byte[] 144; [BitConverter]::GetBytes([uint32]${limits}).CopyTo($limits, 16)
if (-not [Test.Job]::SetInformationJobObject($job, 9, $limits, 144) -or -not [Test.Job]::AssignProcessToJobObject($job, [IntPtr](-1))) { throw "no job" }
& $env:LAUNCH_SCRIPT -Exe $env:STAND_IN_EXE -Arguments "x" -GuardMs 100`;
		const { stdout, stderr } = spawnSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script], { encoding: "utf8", windowsHide: true, env: { ...env, LAUNCH_SCRIPT: fileURLToPath(new URL("../studio/launch.ps1", import.meta.url)) } });
		const pid = Number(/^pid=(\d+)/m.exec(stdout)?.[1] ?? assert.fail(`${what}: ${stdout}${stderr}`));
		pids.push(pid);
		if (lives) assert(alive(pid), `${what}: ended with its launcher`);
		else await until(() => !alive(pid), `${what}: the end of what is in it`);
	}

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
	// A Studio that belongs to another running job: not closed and not used again by anybody else; its own job does both, and so does
	// everybody once that job has ended
	{
		const file = path.join(directory, "job.lock"), job = `${process.pid}:${file}`, theirs = changed({ session: job });
		const close = (session, given = theirs) => {
			let would = null;
			const { ok, message } = closeLaunched(first.pid, given, targets => (would = killOwn(targets, { record: true })), { session });
			return [ok, would?.ended.length ?? 0, /another job started it and still runs/.test(message)];
		};
		fs.writeFileSync(file, "");
		assert.deepEqual([close(null), close(`${process.pid}:${file}2`), close(job), close(job, studios)], [[false, 0, true], [false, 0, true], [true, 1, false], [true, 1, false]]);
		assert.deepEqual([anothers(theirs[0]), anothers(theirs[0], job), anothers(studios[0], job)], [true, false, false]);
		// through the commands, as a job in the queue runs them
		fs.rmSync(file);
		assert.deepEqual([close(null), anothers(theirs[0])], [[true, 1, false], false]);
		fs.writeFileSync(list, JSON.stringify(studios));
	}
	// What counts as still running, for --list and for using one again
	assert.deepEqual(stillRunning(studios), studios);
	assert.deepEqual(stillRunning(changed({ created: later })), [studios[1]]);
	assert.deepEqual(stillRunning(changed({ created: undefined })), [studios[1]]);
	assert.deepEqual(stillRunning([]), []);

	// One that hands over to another process and ends: the one that runs in the end is said and written down
	const handed = [];
	for (const [what, standIn, guarded] of [
		["on the user's desktop", { STAND_IN_HANDS_OVER: "1" }, true],
		["twice", { STAND_IN_HANDS_OVER: "2" }, true],
		["on the launcher's own desktop, where the start waits for a window", { STAND_IN_HANDS_OVER: "1", STAND_IN_WINDOW: "1" }, false],
	]) {
		let output;
		for (const seconds of guarded ? [4, 16, 64] : [0]) {
			const kept = fs.readFileSync(list);
			const launch = launcherAs(standIn, "--place", place, "--exe", exe, "--new", ...guarded ? ["--user-desktop", "--guard-seconds", String(seconds)] : []);
			output = launch.output;
			assert.equal(launch.status, 0, `${what}: ${output}`);
			if (/handed over/.test(output)) break;
			// (it hands over after 0.3 s of its own, which a busy PC may not give it while the launcher guards: again, guarded longer)
			const { pid } = written().at(-1);
			await until(() => !alive(pid), `${what}: the first one to end`);
			fs.writeFileSync(list, kept);
		}
		const [, from, to] = /\(pid (\d+)\) handed over to Studio .* \(pid (\d+)\)/.exec(output) ?? assert.fail(`${what}: ${output}`);
		pids.push(Number(to));
		const last = written().at(-1);
		assert.equal(last.pid, Number(to), what);
		assert(!alive(Number(from)) && alive(last.pid), what);
		assert.deepEqual(stillRunning([last]), [last], what);
		handed.push(last);
	}
	// One that ends and leaves nothing: the start failed, and nothing is written down
	const before = written();
	for (const guards of [[1, 8, 64], [null]]) {
		let dead;
		for (const seconds of guards) {
			dead = launcherAs({ STAND_IN_HANDS_OVER: "0" }, "--place", place, "--exe", exe, "--new", ...seconds ? ["--user-desktop", "--guard-seconds", String(seconds)] : []);
			if (dead.status !== 0 || seconds === guards.at(-1)) break;
			// (it had no turn to end in while the launcher guarded: again, guarded longer)
			const { pid } = written().at(-1);
			await until(() => !alive(pid), "the one that only ends to end");
			fs.writeFileSync(list, JSON.stringify(before));
		}
		assert.equal(dead.status, 1, dead.output);
		assert.match(dead.output, /ended right after it started[^]*Studio did not start/);
		assert.deepEqual(written(), before);
	}

	// The commands, on the stand-ins: a stranger's number is refused, the launcher's own are closed, the others live on
	const refused = launcher("--close", String(stranger.pid));
	assert.equal(refused.status, 1, refused.output);
	assert.match(refused.output, /left alone/);
	for (const { pid } of [first, ...handed]) {
		const closed = launcher("--close", String(pid));
		assert.equal(closed.status, 0, closed.output);
		assert.match(closed.output, new RegExp(`stopped Studio ${pid}`));
		await until(() => !alive(pid), "the closed one to be gone");
	}
	assert(alive(second.pid) && alive(stranger.pid), "the others live on");
	assert.deepEqual(written(), [second]);
	assert.match(launcher("--list").output, new RegExp(`^pid ${second.pid} .*\\s*$`));
	console.log("studio-launcher: passed");
} finally {
	fs.rmSync(flag, { force: true }); // (what is left ends by itself)
	await until(() => !pids.some(alive), "the stand-ins to end");
	fs.rmSync(directory, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 }); // (Windows can hold a program's file a moment longer than the program)
}
