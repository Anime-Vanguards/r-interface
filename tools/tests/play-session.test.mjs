// tools/play: a play session whose engine dies (run.mjs), and a hidden-desktop run that has to be stopped (hidden_desktop.py).
//
//   node --test tools/tests/play-session.test.mjs
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const at = file => fileURLToPath(new URL(`../play/${file}`, import.meta.url));

test("a command sent to an engine that has just died fails that session, not the whole run", () => {
	// Node as the engine: it finds no program named `play`, and ends. The caller is held still meanwhile, so it writes to the
	// pipe before it has heard of the end.
	const code = `import { session } from ${JSON.stringify(new URL("../play/run.mjs", import.meta.url).href)};
		const engine = session(process.execPath, [], process.env);
		const ready = engine.ready.catch(error => error.message);
		Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 3000);
		const sent = await engine.send({ cmd: "state" }).catch(error => error.message);
		await new Promise(resolve => setTimeout(resolve, 200));
		console.log(JSON.stringify([await ready, sent]));`;
	const run = spawnSync(process.execPath, ["--input-type=module", "-e", code], { encoding: "utf8", windowsHide: true, timeout: 120_000 });
	assert.equal(run.status, 0, run.stderr);
	for (const message of JSON.parse(run.stdout.trim().split("\n").pop())) assert.match(message, /^r-interface play exited \(1\)/);
});

test("run --timeout ends a command that could not be put in a job of its own", { skip: process.platform !== "win32" }, () => {
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-no-job-"));
	const script = path.join(dir, "no-job.py");
	// (as in a launcher's job that lets its children neither leave nor nest)
	fs.writeFileSync(script, `import importlib.util, sys
spec = importlib.util.spec_from_file_location("hidden_desktop", sys.argv[1])
hidden = importlib.util.module_from_spec(spec)
spec.loader.exec_module(hidden)
class Kernel:
    def __getattr__(self, name):
        return (lambda *_: 0) if name == "AssignProcessToJobObject" else getattr(real, name)
real = hidden.kernel32
hidden.kernel32 = Kernel()
code = hidden.run([sys.argv[2], "-e", "setTimeout(() => {}, 60000)"], timeout=2)
print("ended", code)
`);
	try {
		const run = spawnSync(process.env.PYTHON || "python", [script, at("hidden_desktop.py"), process.execPath], { encoding: "utf8", windowsHide: true, timeout: 45_000 });
		if (run.error?.code === "ENOENT") return; // (no Python here)
		assert.match(run.stdout ?? "", /ended 124/, `${run.error ?? ""} ${run.stdout} ${run.stderr}`);
	} finally {
		fs.rmSync(dir, { recursive: true, force: true });
	}
});
