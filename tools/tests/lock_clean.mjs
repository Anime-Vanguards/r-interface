// The Studio lock (cli/lock.mjs) stays with a holder that lives, and `r-interface clean` (cli/clean.mjs) links an output's image
// to the cache's own file.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-lock-"));
const lock = path.join(dir, "studio.lock");
process.env.R_INTERFACE_STUDIO_LOCK = lock;
process.env.R_INTERFACE_STATE_DIR = path.join(dir, "state");
try {
	const { acquireStudioLock } = await import("../../cli/lock.mjs");
	const { clean } = await import("../../cli/clean.mjs");
	const waiting = ms => acquireStudioLock("test", ms).then(release => { release(); return "taken"; }, () => "waited");

	// A lock file somebody is still writing is not a dead holder's; one that stays unreadable is
	fs.writeFileSync(lock, "");
	assert.equal(await waiting(50), "waited");
	assert.ok(fs.existsSync(lock), "a lock being written stays");
	const old = new Date(Date.now() - 60 * 1000);
	fs.utimesSync(lock, old, old);
	assert.equal(await waiting(5000), "taken");

	// A dead holder's lock is taken; a live one's stays
	const dead = spawnSync(process.execPath, ["-e", ""]).pid;
	fs.writeFileSync(lock, JSON.stringify({ pid: dead, owner: "dead", since: Date.now() }));
	assert.equal(await waiting(5000), "taken");
	fs.writeFileSync(lock, JSON.stringify({ pid: process.ppid, owner: "live", since: Date.now() }));
	assert.equal(await waiting(50), "waited");
	assert.equal(JSON.parse(fs.readFileSync(lock, "utf8")).owner, "live");
	fs.rmSync(lock);

	// A holder goes on saying that it lives however long it works, so its lock is never the ten minutes old that give it away
	const intervals = [];
	const setIntervalNow = globalThis.setInterval;
	globalThis.setInterval = (run, ms) => { intervals.push([run, ms]); return { unref() {} }; };
	const release = await acquireStudioLock("long").finally(() => { globalThis.setInterval = setIntervalNow; });
	const taken = JSON.parse(fs.readFileSync(lock, "utf8"));
	fs.writeFileSync(lock, JSON.stringify({ ...taken, since: taken.since - 11 * 60 * 1000 }));
	assert.ok(intervals[0][1] <= 5 * 60 * 1000);
	intervals[0][0]();
	const refreshed = JSON.parse(fs.readFileSync(lock, "utf8"));
	assert.ok(Date.now() - refreshed.since < 60 * 1000);
	assert.deepEqual([refreshed.pid, refreshed.owner, refreshed.taken], [process.pid, "long", taken.taken]);
	release();
	assert.ok(!fs.existsSync(lock));
	// (and it never writes over, nor removes, a lock another program took since)
	fs.writeFileSync(lock, JSON.stringify({ pid: process.ppid, owner: "other", since: 1 }));
	intervals[0][0]();
	release();
	assert.deepEqual(JSON.parse(fs.readFileSync(lock, "utf8")), { pid: process.ppid, owner: "other", since: 1 });
	fs.rmSync(lock);

	// tools/studio-lock.mjs: a command's exit code is its own, and the lock is held while it runs
	const tool = fileURLToPath(new URL("../studio-lock.mjs", import.meta.url));
	const script = path.join(dir, "held.mjs");
	fs.writeFileSync(script, `import fs from "node:fs"; process.exit(fs.existsSync(${JSON.stringify(lock)}) ? 7 : 8);`);
	assert.equal(spawnSync(process.execPath, [tool, "--", "node", `"${script}"`], { stdio: "ignore", windowsHide: true, shell: false }).status, 7);
	assert.ok(!fs.existsSync(lock));

	// clean: the first copy met has another size than the cache's file of that name, a later one is the cache's bytes
	const cached = path.join(dir, "state", "assets", "1.png");
	const outs = ["a", "b"].map(name => path.join(dir, "out", name, "assets", "1.png"));
	for (const file of [cached, ...outs]) fs.mkdirSync(path.dirname(file), { recursive: true });
	fs.writeFileSync(cached, Buffer.alloc(5000, 1));
	fs.writeFileSync(outs[0], Buffer.alloc(4000, 2));
	fs.writeFileSync(outs[1], Buffer.alloc(5000, 1));
	for (const file of outs) fs.writeFileSync(path.join(path.dirname(file), "..", "manifest.json"), "{}");
	clean({ root: path.join(dir, "out") });
	const inode = file => fs.statSync(file, { bigint: true }).ino;
	assert.equal(inode(outs[1]), inode(cached), "linked to the cache's file");
	assert.notEqual(inode(outs[0]), inode(cached));
	console.log("Studio lock: a file being written, a dead and a live holder, a long hold, the command; clean: the cache's own file");
} finally {
	fs.rmSync(dir, { recursive: true, force: true });
}
