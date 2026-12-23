// Which Studios on launch.mjs's list (cli/studio.mjs launchedStudios) are still the ones it started, and closing one of them. The list holds each
// one's number, start time (`created`) and program as they were at the launch; all three have to match.
import { killOwn } from "./own-process.mjs";

const proof = ({ pid, created, exe }) => ({ pid, created, exe });
const provable = studio => Boolean(studio.pid && studio.created && studio.exe);

// Those of `studios` that still run (looks only)
export function stillRunning(studios, end = killOwn) {
	const known = studios.filter(provable);
	const { ended, skipped } = end(known.map(proof), { record: true });
	return known.filter(studio => ended.some(p => p.pid === studio.pid) && !skipped.some(p => p.pid === studio.pid));
}

// Ends the Studio with this number if it is on the list and still the one that was started. Returns { ok, message, studios: the list from then on }.
export function closeLaunched(pid, studios, end = killOwn) {
	const studio = studios.find(entry => entry.pid === pid);
	const left = why => ({ ok: false, message: `process ${pid} is left alone: ${why}`, studios });
	if (!studio) return left("the launcher closes only a Studio it started itself, and this number isn't on its list (--list)");
	if (!provable(studio)) return left("its start time wasn't written down when it was launched, so it can't be told from another process that has the number now");
	const { ended, skipped } = end([proof(studio)]);
	const skip = skipped.find(p => p.pid === pid);
	if (skip) return left(skip.why);
	return { ok: true, message: ended.some(p => p.pid === pid) ? `stopped Studio ${pid}` : `Studio ${pid} had already ended`, studios: studios.filter(entry => entry !== studio) };
}
