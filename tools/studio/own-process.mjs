// Ending a process that is provably ours. Its number alone proves nothing: Windows gives it to another process once ours has ended, and that
// can be the Studio somebody works in. So whoever starts a process writes down its start time and program too, and both are checked here
// right before the end. Used by tools/studio/launch.mjs --close and by the Studio harness.
import path from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const KILL_OWN = path.join(path.dirname(fileURLToPath(import.meta.url)), "kill-own.ps1");

// Ends the given processes ([{ pid, created, exe }]) and what they started. kill-own.ps1 holds each one open, checks its start time and
// program, and only then ends it through what it holds. Returns { ended: [{ pid, exe, started }], skipped: [{ pid, why }] }; one that is gone
// is in neither. record: nothing is touched, `ended` is whom it would end (the tests).
export function killOwn(targets, { record = false } = {}) {
	if (!targets.length) return { ended: [], skipped: [] };
	const out = execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", KILL_OWN], { encoding: "utf8", windowsHide: true, timeout: 60000, env: { ...process.env, SH_KILL_OWN: JSON.stringify(targets), SH_KILL_OWN_RECORD: record ? "1" : "" } });
	return JSON.parse(out);
}
