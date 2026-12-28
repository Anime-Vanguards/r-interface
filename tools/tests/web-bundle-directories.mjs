// tools/web/bundle.mjs directoryList: the page makes the parent of every file it writes. A story outside
// the project sat under /ext/<hash of the file>/ while the list held /ext/<hash of its folder>/<folder>,
// so the page's FS.writeFile failed (ErrnoError) before the story mounted.
import assert from "node:assert/strict";
import { directoryList, gzipWasm } from "../web/bundle.mjs";

assert.deepEqual(
	directoryList(
		["/project", "/project/source", "/project/source/Empty", "/ext/881beadd0f76/proto"],
		["/ext/49ad7cbae204/HeaderMotion.story.luau", "/project/source/Module.luau", "/r-interface/web-images.json"],
	),
	["/ext/49ad7cbae204", "/project", "/project/source", "/project/source/Empty", "/r-interface"],
);
assert.deepEqual(directoryList([], ["/top.json"]), ["/"]);

// native/web/host.js wheelNotches + native/web/index.html wheel listener:
// Shift+wheel swapped onto deltaX by the browser still produces notches and forwards `shift: true`.
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const hostSource = fs.readFileSync(path.join(root, "native", "web", "host.js"), "utf8");
const sandbox = { console, Math, Number, Array, Object, String, Boolean, JSON, Uint8Array, Promise, performance: { now: () => 0 }, setTimeout };
sandbox.globalThis = sandbox;
vm.runInNewContext(hostSource, sandbox);
const { wheelNotches } = sandbox.RInterfaceHost;

assert.equal(wheelNotches({ deltaX: 0, deltaY: 100, deltaMode: 0, shiftKey: false }, 600), -0.5, "plain vertical wheel down");
assert.equal(wheelNotches({ deltaX: 0, deltaY: -100, deltaMode: 0, shiftKey: false }, 600), 0.5, "plain vertical wheel up");
assert.equal(wheelNotches({ deltaX: 100, deltaY: 0, deltaMode: 0, shiftKey: true }, 600), -0.5, "Shift+wheel swapped to +deltaX");
assert.equal(wheelNotches({ deltaX: -100, deltaY: 0, deltaMode: 0, shiftKey: true }, 600), 0.5, "Shift+wheel swapped to -deltaX");
assert.equal(wheelNotches({ deltaX: 3, deltaY: 0, deltaMode: 1, shiftKey: true }, 600), -0.5, "Shift+wheel line deltaMode");
assert.equal(wheelNotches({ deltaX: 100, deltaY: 0, deltaMode: 0, shiftKey: false }, 600), 0, "unshifted deltaX stays ignored");

const indexHtml = fs.readFileSync(path.join(root, "native", "web", "index.html"), "utf8");
assert.match(indexHtml, /type:\s*"wheel"[^}]*shift:\s*Boolean\(event\.shiftKey\)/, "index.html must forward shiftKey on wheel events");

// A module the browser can't start ends the load with its reason: the loader's own promise never settles then, and the page
// stayed on "Loading"
{
	Object.assign(sandbox, { Blob, DecompressionStream, Response });
	const answer = body => new Response(body === null ? gzipWasm(Buffer.from("wasm")) : JSON.stringify(body));
	sandbox.fetch = async url => answer(url.endsWith("bundle.json") ? { parts: [], module: "r_interface_web.wasm", stories: [], dirs: [], files: [], empty: [] } : null);
	sandbox.WebAssembly = { instantiate: async () => { throw new Error("no exception handling"); } };
	// (Emscripten's loader: only the success callback settles it)
	sandbox.createRInterfaceWeb = options => new Promise(resolve => options.instantiateWasm({}, resolve));
	const late = new Promise((resolve, reject) => setTimeout(() => reject(new Error("the load never ended")), 5000).unref());
	await assert.rejects(Promise.race([sandbox.RInterfaceHost.load({ canvas: {} }), late]), /no exception handling/);
}

// stop() and start() before the queued tick ran: one loop goes on, not two
{
	const queued = [];
	sandbox.requestAnimationFrame = tick => queued.push(tick);
	const setTimeoutBefore = sandbox.setTimeout;
	sandbox.setTimeout = () => 0;
	const host = new sandbox.RInterfaceHost({ cwrap: () => () => 0 }, { stories: [] }, {});
	host.frame = () => ({});
	let frames = 0;
	const display = () => queued.splice(0).forEach(tick => tick(0));
	host.start(() => frames++);
	host.stop();
	host.start(() => frames++);
	display();
	display();
	assert.equal(frames, 2, "one frame per display frame after a quick stop and start");
	host.stop();
	display();
	assert.equal(frames, 2, "none once stopped");
	sandbox.setTimeout = setTimeoutBefore;
}

console.log("web bundle directories & host wheel, load, loop: ok");
