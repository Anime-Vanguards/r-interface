// Cross-process lock for the shared Roblox Studio session. Studio has one viewport, so anything that
// mounts GUI into CoreGui and captures it must run exclusively; parallel agents queue here.

// Studio is one per machine, so the lock is too: R_INTERFACE_STUDIO_LOCK, else <temp>/r-interface/studio.lock, shared by
// every renderer checkout and state dir and written into none of them.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";

export const LOCK_FILE = path.resolve(process.env.R_INTERFACE_STUDIO_LOCK || path.join(os.tmpdir(), "r-interface", "studio.lock"));
// A holder says it lives by writing `since` anew every REFRESH_MS, however long it holds the lock: one that stopped for
// STALE_MS is dead (its pid another program's by now) or stuck
const STALE_MS = 10 * 60 * 1000;
const REFRESH_MS = 60 * 1000;
// A lock file that can't be read is one being written, unless it stays so
const UNREADABLE_MS = 10 * 1000;
const WAIT_MS = 45 * 60 * 1000;

const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

function processAlive(pid) {
	try {
		process.kill(pid, 0);
		return true;
	} catch (error) {
		return error.code === "EPERM";
	}
}

function readHolder(file) {
	try {
		return JSON.parse(fs.readFileSync(file, "utf8"));
	} catch {
		return null;
	}
}

const live = holder => !!holder && processAlive(holder.pid) && Date.now() - holder.since <= STALE_MS;

// Whether the lock file is one a dead or stuck holder left behind
function abandoned() {
	const holder = readHolder(LOCK_FILE);
	if (holder) return !live(holder);
	const written = fs.statSync(LOCK_FILE, { throwIfNoEntry: false })?.mtimeMs;
	return written !== undefined && Date.now() - written > UNREADABLE_MS;
}

// { file, pid, owner, taken, since } of whoever holds the Studio lock (`taken`: when it got it), or null (r-interface doctor)
export function studioLockHolder() {
	const holder = readHolder(LOCK_FILE);
	return live(holder) ? { file: LOCK_FILE, ...holder } : null;
}

function tryAcquire(owner) {
	fs.mkdirSync(path.dirname(LOCK_FILE), { recursive: true });
	try {
		const handle = fs.openSync(LOCK_FILE, "wx");
		fs.writeSync(handle, JSON.stringify({ pid: process.pid, owner, taken: Date.now(), since: Date.now() }));
		fs.closeSync(handle);
		return true;
	} catch (error) {
		if (error.code !== "EEXIST") throw error;
	}

	if (abandoned()) fs.rmSync(LOCK_FILE, { force: true });
	return false;
}

export async function acquireStudioLock(owner = "r-interface", waitMs = WAIT_MS) {
	const started = Date.now();
	let lastNotice = null;
	while (!tryAcquire(owner)) {
		if (Date.now() - started > waitMs) throw new Error("timed out waiting for the Studio lock");
		const holder = studioLockHolder();
		const detail = holder
			? ` held by ${holder.owner || "unknown"} (pid ${holder.pid}, ${Math.max(0, Math.round((Date.now() - (holder.taken ?? holder.since)) / 1000))} s ago)`
			: "";
		const key = holder ? `${holder.pid}:${holder.owner}:${holder.taken ?? holder.since}` : "unknown";
		if (key !== lastNotice) {
			process.stderr.write(`r-interface: waiting for the Studio lock${detail} (${LOCK_FILE})\n`);
			lastNotice = key;
		}
		await sleep(1000);
	}
	const refresh = setInterval(() => {
		const holder = readHolder(LOCK_FILE);
		if (holder?.pid !== process.pid) return;
		try {
			fs.writeFileSync(LOCK_FILE, JSON.stringify({ ...holder, since: Date.now() }));
		} catch {
			// the next one does it
		}
	}, REFRESH_MS);
	refresh.unref();
	return () => {
		clearInterval(refresh);
		if (readHolder(LOCK_FILE)?.pid === process.pid) fs.rmSync(LOCK_FILE, { force: true });
	};
}

export async function withStudioLock(owner, fn) {
	const release = await acquireStudioLock(owner);
	try {
		return await fn();
	} finally {
		release();
	}
}
