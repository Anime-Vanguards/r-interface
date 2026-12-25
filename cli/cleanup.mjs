// Leftovers in the state dir (cli/paths.mjs) that nothing reads at run time. `r-interface doctor` reports them,
// `r-interface doctor --fix` removes them:
//
//   native-app/r-interface-<hash>.exe      engine binaries the manifest no longer names (a build's new
//                                         binary is kept until its manifest is written; a binary in use
//                                         is skipped)
//
// Kept: native-app/target (cargo's incremental build: a rebuild after an edit takes seconds instead of
// minutes), native-app/source (the pinned sources the build compiles) and every cache (assets, fonts,
// hinted metrics, Studio snapshots).

import fs from "node:fs";
import path from "node:path";
import { list, measure } from "./clean.mjs";
import { stateDir } from "./paths.mjs";

// Engine binaries in `directory` (<state dir>/native-app) its manifest does not name
function nativeAppLeftovers(directory, { minAgeMs = 10 * 60 * 1000 } = {}) {
	let manifest, manifestTime;
	try {
		const file = path.join(directory, "manifest.json");
		manifest = JSON.parse(fs.readFileSync(file, "utf8"));
		manifestTime = fs.statSync(file).mtimeMs;
	} catch {
		return [];
	}
	const found = [];
	for (const entry of list(directory)) {
		if (!entry.isFile() || !/^r-interface-[0-9a-f]{64}(\.exe)?$/.test(entry.name) || entry.name === manifest.executable) continue;
		const file = path.join(directory, entry.name);
		const time = fs.statSync(file).mtimeMs;
		// A build writes its binary before its manifest: only binaries older than both the manifest and a margin
		if (time < manifestTime && Date.now() - time > minAgeMs) found.push({ path: file, what: "superseded engine binary" });
	}
	return found;
}

// [{ path, what, bytes, files }] of the state dir's leftovers
export function stateLeftovers(dir = stateDir()) {
	return nativeAppLeftovers(path.join(dir, "native-app")).map(item => ({ ...item, ...measure(item.path) }));
}

// Removes them: { removed: [items], failed: [{ ...item, error }], bytes, files } (bytes / files removed)
export function removeLeftovers(items) {
	const result = { removed: [], failed: [], bytes: 0, files: 0 };
	for (const item of items) {
		try {
			fs.rmSync(item.path, { recursive: true, force: true, maxRetries: 2 });
			result.removed.push(item);
			result.bytes += item.bytes || 0;
			result.files += item.files || 0;
		} catch (error) {
			// e.g. a binary a running engine uses (Windows)
			result.failed.push({ ...item, error: error.code || error.message });
		}
	}
	return result;
}

export const megabytes = bytes => `${(bytes / 1024 / 1024).toFixed(1)} MB`;
