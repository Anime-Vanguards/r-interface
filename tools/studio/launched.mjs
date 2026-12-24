// Which Studios on launch.mjs's list (cli/studio.mjs launchedStudios) are still the ones it started, and closing one of them. The list holds each
// one's number, start time (`created`) and program as they were at the launch; all three have to match. A Studio started inside a job of a
// queue also carries that job (`session`, "<pid>:<lock file>"): while the job runs, no other one uses the Studio again or closes it.
import fs from "node:fs";
import { killOwn } from "./own-process.mjs";

const proof = ({ pid, created, exe }) => ({ pid, created, exe });
const provable = studio => Boolean(studio.pid && studio.created && studio.exe);

// Whether the job a Studio was started in still runs: its process lives and its lock file is there
function runs(session) {
	const [, pid, file] = /^(\d+):(.+)$/.exec(session) ?? [];
	if (!pid || !fs.existsSync(file)) return false;
	try {
		process.kill(Number(pid), 0); // (signal 0 only asks)
		return true;
	} catch (error) {
		return error.code === "EPERM";
	}
}
// Whether `studio` belongs to another job than `session` (null: outside any) that still runs
export const anothers = (studio, session = null, live = runs) => Boolean(studio.session) && studio.session !== session && live(studio.session);

// Those of `studios` that still run (looks only)
export function stillRunning(studios, end = killOwn) {
	const known = studios.filter(provable);
	const { ended, skipped } = end(known.map(proof), { record: true });
	return known.filter(studio => ended.some(p => p.pid === studio.pid) && !skipped.some(p => p.pid === studio.pid));
}

// Ends the Studio with this number if it is on the list and still the one that was started. Returns { ok, message, studios: the list from then on }.
export function closeLaunched(pid, studios, end = killOwn, { session = null, live = runs } = {}) {
	const studio = studios.find(entry => entry.pid === pid);
	const left = why => ({ ok: false, message: `process ${pid} is left alone: ${why}`, studios });
	if (!studio) return left("the launcher closes only a Studio it started itself, and this number isn't on its list (--list)");
	if (!provable(studio)) return left("its start time wasn't written down when it was launched, so it can't be told from another process that has the number now");
	if (anothers(studio, session, live)) return left("another job started it and still runs; its own end closes it");
	const { ended, skipped } = end([proof(studio)]);
	const skip = skipped.find(p => p.pid === pid);
	if (skip) return left(skip.why);
	return { ok: true, message: ended.some(p => p.pid === pid) ? `stopped Studio ${pid}` : `Studio ${pid} had already ended`, studios: studios.filter(entry => entry !== studio) };
}
