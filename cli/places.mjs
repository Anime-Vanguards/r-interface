// A project's places (docs/projects.md): named sets of source roots, read from the project's r-interface.json,
// for runs that give no --roots (r-interface render / stories / sweep, the tools that mount a project).
//
//   { "places": [ { "name": "client", "roots": ["shared", "client"] }, { "name": "server", "roots": ["shared", "server"] } ] }
//
// Roots are relative to the project directory (absolute ones are kept as they are). The engine reads its
// per-root settings from the same r-interface.json (placeIds, modelAssets, ...) keyed by the root folder's name, so
// roots are usually direct children of the project. The first place is the default. A project without
// `places` (or without an r-interface.json) has one place, "default", whose root is the project directory itself.
// native/src/places.rs reads the same file the same way: comments and trailing commas are fine, and one that can't be
// read is said on stderr.

import fs from "node:fs";
import path from "node:path";
import { parseJsonc } from "./rojo.mjs";

export const DEFAULT_PLACE = "default";

const refused = new Set();

// What the project directory `dir`'s r-interface.json holds; null without one, and for one that can't be read, which is
// said once: a run that quietly left the file out would mount and compare something else than the project asks for
export function readSettings(dir) {
	const file = path.join(path.resolve(String(dir)), "r-interface.json");
	try {
		return parseJsonc(fs.readFileSync(file, "utf8").replace(/^\ufeff/, ""));
	} catch (error) {
		if (error.code !== "ENOENT" && error.code !== "ENOTDIR" && !refused.has(file)) {
			refused.add(file);
			process.stderr.write(`r-interface: ${file} is not used: ${error.message}\n`);
		}
		return null;
	}
}

// [{ name, roots: [absolute dirs] }] in the order r-interface.json lists them; never empty
export function readPlaces(project) {
	const dir = path.resolve(String(project));
	const declared = readSettings(dir)?.places;
	const places = [];
	for (const place of Array.isArray(declared) ? declared : []) {
		const name = place && typeof place.name === "string" ? place.name : "";
		if (!name || places.some(known => known.name === name)) continue;
		const roots = Array.isArray(place.roots) ? place.roots.filter(root => typeof root === "string" && root).map(root => path.resolve(dir, root)) : [];
		places.push({ name, roots });
	}
	if (!places.length) places.push({ name: DEFAULT_PLACE, roots: [dir] });
	return places;
}

// The roots of the named place (the default place when `place` is not given); [] for a place the project
// does not have
export function placeRoots(project, place) {
	const places = readPlaces(project);
	const found = place ? places.find(item => item.name === place) : places[0];
	return found ? [...found.roots] : [];
}

const inside = (root, file) => {
	const relative = path.relative(root, file);
	return relative === "" || (!relative.startsWith("..") && !path.isAbsolute(relative));
};

// The place a file runs in: the first place with a root that holds it, else the default place
export function placeOf(project, file) {
	const places = readPlaces(project);
	const resolved = path.resolve(String(file));
	return (places.find(place => place.roots.some(root => inside(root, resolved))) || places[0]).name;
}
