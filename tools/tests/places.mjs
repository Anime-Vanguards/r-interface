// A project's places from its r-interface.json (cli/places.mjs; native/src/places.rs reads the same file).
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { DEFAULT_PLACE, placeOf, placeRoots, readPlaces, readSettings } from "../../cli/places.mjs";

const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-places-test-"));
try {
	// No r-interface.json, or one without places: one default place at the project's root
	assert.deepEqual(readPlaces(dir), [{ name: DEFAULT_PLACE, roots: [dir] }]);
	fs.writeFileSync(path.join(dir, "r-interface.json"), JSON.stringify({ placeIds: {} }));
	assert.deepEqual(placeRoots(dir), [dir]);
	assert.equal(placeOf(dir, path.join(dir, "a", "b.story.luau")), DEFAULT_PLACE);

	// Declared places keep their order (a byte-order mark is fine; a repeated name is ignored)
	fs.writeFileSync(path.join(dir, "r-interface.json"), "﻿" + JSON.stringify({ places: [
		{ name: "client", roots: ["shared", "client"] },
		{ name: "server", roots: ["shared", "server"] },
		{ name: "client", roots: ["other"] },
		{ roots: ["nameless"] },
	] }));
	assert.deepEqual(readPlaces(dir).map(place => place.name), ["client", "server"]);
	assert.deepEqual(placeRoots(dir, "server"), [path.join(dir, "shared"), path.join(dir, "server")]);
	assert.deepEqual(placeRoots(dir), placeRoots(dir, "client"));
	assert.deepEqual(placeRoots(dir, "missing"), []);
	assert.equal(placeOf(dir, path.join(dir, "server", "X.story.luau")), "server");
	assert.equal(placeOf(dir, path.join(dir, "shared", "X.story.luau")), "client", "a shared root runs with the first place");
	assert.equal(placeOf(dir, path.join(dir, "serverless", "X.story.luau")), "client", "a prefix of a folder name is not inside it");
	assert.equal(placeOf(os.tmpdir(), path.join(dir, "X.story.luau")), DEFAULT_PLACE);

	// Comments and trailing commas are read, as the engine reads them; a file that can't be read is said, once
	fs.writeFileSync(path.join(dir, "r-interface.json"), '{\n\t// the game\n\t"places": [ { "name": "client", "roots": ["client"], }, ],\n}');
	assert.deepEqual(readPlaces(dir), [{ name: "client", roots: [path.join(dir, "client")] }]);
	fs.writeFileSync(path.join(dir, "r-interface.json"), '{ "places": [ { "name": "client" ');
	const said = [];
	const write = process.stderr.write;
	process.stderr.write = text => said.push(text);
	try {
		assert.deepEqual(readPlaces(dir), [{ name: DEFAULT_PLACE, roots: [dir] }]);
		assert.equal(readSettings(dir), null);
	} finally {
		process.stderr.write = write;
	}
	assert.equal(said.length, 1, said.join(""));
	assert.ok(said[0].startsWith(`r-interface: ${path.join(dir, "r-interface.json")} is not used: `), said[0]);
	console.log("Project places: default place, declared order, roots, file places, comments, an unreadable file");
} finally {
	fs.rmSync(dir, { recursive: true, force: true });
}
