// Snapshot defaults must not import one project's Studio instances into another project's runtime.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";
import { PNG } from "pngjs";
import { nativeDoctor, recordSummary, renderOutDir, snapshotDir } from "../../cli/r-interface.mjs";
import { luauString } from "../../cli/studio.mjs";
import { fileName } from "../../cli/paths.mjs";
import { treeLines } from "../../cli/inspect.mjs";
import { detectRojoProject, instancePathOf, isDataModel, parseJsonc, rojoMounts } from "../../cli/rojo.mjs";

// File names from free text: what Windows refuses becomes "_", a device name gets a "_", a long stem is cut to 255
// UTF-8 bytes with its extension kept, trailing dots and spaces go, and the rest is kept as written
assert.equal(fileName('crop-Row:1 (Two) <a/b\\c|d?e*f"\tg', ".png"), "crop-Row_1 (Two) _a_b_c_d_e_f__g.png");
assert.equal(fileName("crop-H:One", ".png"), "crop-H_One.png");
assert.equal(fileName("crop-Ends. .", ".png"), "crop-Ends. ..png");
assert.equal(fileName("tag. ."), "tag");
assert.equal(fileName(". ."), "_");
assert.equal(fileName("con"), "con_");
assert.equal(fileName("NUL", ".png"), "NUL_.png");
assert.equal(fileName("Com1.tar"), "Com1_.tar");
assert.equal(fileName("console"), "console");
assert.equal(fileName("é".repeat(200), ".png"), `${"é".repeat(125)}.png`);
assert.equal(fileName("\u{1f600}".repeat(70)), "\u{1f600}".repeat(63));
assert.equal(renderOutDir({ out: "out/tags", tag: "pc:1 ." }, "Story"), path.resolve("out/tags", "pc_1"));

// Luau string literals: quotes and backslashes escaped, control characters as Luau's \ddd (not JSON's \uXXXX)
assert.equal(luauString('a"b\\c'), '"a\\"b\\\\c"');
assert.equal(luauString("line\nnext\ttab\u0001\u007f!"), '"line\\nnext\\ttab\\001\\127!"');
assert.equal(luauString("\u00e9\u{1f600}"), '"\u00e9\u{1f600}"');
assert.equal(luauString("\ud800"), '"\ufffd"');
assert.equal(luauString(12), '"12"');

// `r-interface record` takes the engine's summary from a run that ended: exit 0, or exit 1 with status "error" (the engine's exit
// for a failed run, which `r-interface record` reports with its own exit 2); an exit 1 without that summary is a failure
const failed = { status: "error", failure: "boom" };
assert.deepEqual(recordSummary(1, `r-interface: record error; 31 frames\n${JSON.stringify(failed)}\n`), failed);
assert.deepEqual(recordSummary(0, `${JSON.stringify({ status: "ok" })}\r\n`), { status: "ok" });
assert.equal(recordSummary(1, `${JSON.stringify({ status: "ok" })}\n`), null);
assert.equal(recordSummary(1, ""), null);
assert.equal(recordSummary(126, `${JSON.stringify(failed)}\n`), null);
const root = fileURLToPath(new URL("../../", import.meta.url));
// No project or place has an implicit Studio snapshot: they load only when --snapshot-dir names one
{
	const other = path.resolve(root, "out/another-project");
	const snapshot = path.resolve(root, "out/a-snapshot");
	const exists = fs.existsSync;
	fs.existsSync = () => true;
	try {
		assert.equal(snapshotDir({}), undefined);
		assert.equal(snapshotDir({ project: other }), undefined);
		assert.equal(snapshotDir({ project: other, place: "client" }), undefined);
		assert.equal(snapshotDir({ project: other, roots: "custom" }), undefined);
		assert.equal(snapshotDir({ project: other, "snapshot-dir": snapshot }), snapshot);
		assert.equal(snapshotDir({ "snapshot-dir": snapshot, "no-snapshots": true }), snapshot);
	} finally {
		fs.existsSync = exists;
	}
}
console.log("CLI snapshot isolation: PASS (project, environment, roots, place, explicit opt-in)");

// Rojo projects, stories outside the mounted roots, fixture --controls, physical viewports,
// --json output, --git-ref, the plugin stand-in and `inspect tree --filter` ancestry.
{
	const { parseArgs, resolveViewport } = await import("../../cli/r-interface.mjs");

	assert.deepEqual(parseArgs(["render", "--mount", "A/B=x", "--mount", "C/D=y", "--json"]).mount, ["A/B=x", "C/D=y"]);
	assert.equal(resolveViewport({ viewport: "1800x1350@physical" }), "1200x900");
	assert.equal(resolveViewport({ viewport: "1000x500@physical", scale: "2" }), "500x250");
	assert.equal(resolveViewport({ viewport: "800x600" }), "800x600");
	assert.throws(() => resolveViewport({ viewport: "1001x900@physical" }), /not whole pixels/);

	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-cli-test-"));
	const write = (file, text) => {
		fs.mkdirSync(path.dirname(path.join(dir, file)), { recursive: true });
		fs.writeFileSync(path.join(dir, file), text);
	};
	write("plugin.project.json", JSON.stringify({ name: "MyPlugin", tree: { $path: "src" } }));
	write("game.project.json", JSON.stringify({ name: "Game", tree: { $className: "DataModel",
		ReplicatedStorage: { Shared: { $path: "src" }, Packages: { $className: "Folder", Inner: { $path: { optional: "missing" } } } },
		StarterGui: { Hud: { $className: "ScreenGui" } } } }));
	write("src/init.server.luau", "-- plugin entry");
	write("src/App.luau", `return function(Target, Controls)
	local Label = Instance.new("TextLabel")
	Label.Name = "Title"
	Label.Size = UDim2.fromOffset(200, 40)
	Label.Text = if Controls and Controls.Title then Controls.Title else "Hello"
	Label.Parent = Target
	return Label
end
`);
	write("stories/App.story.luau", `local App = require(game:GetService("ReplicatedStorage").MyPlugin.App)
return { controls = { Title = "Story" }, story = function(Props) App(Props.target, { Title = Props.controls.Title }) end }
`);
	write("stories/fixture.luau", `local App = require(game:GetService("ReplicatedStorage").MyPlugin.App)
return function(Target, Controls) App(Target, Controls) end
`);
	write("stories/Widget.story.luau", `local App = require(game:GetService("ReplicatedStorage").MyPlugin.App)
return function()
	local Widget = plugin:CreateDockWidgetPluginGui("Panel", DockWidgetPluginGuiInfo.new(Enum.InitialDockState.Float, true))
	App(Widget, { Title = "Setting " .. tostring(plugin:GetSetting("Theme")) })
	plugin:CreateToolbar("T"):CreateButton("B", "", "").Click:Connect(function() end)
end
`);

	assert.deepEqual(rojoMounts(path.join(dir, "plugin.project.json")), [{ kind: "mount", path: "ReplicatedStorage/MyPlugin", value: path.join(dir, "src") }]);
	assert.deepEqual(rojoMounts(path.join(dir, "plugin.project.json"), { at: "ServerStorage/P" })[0].path, "ServerStorage/P");
	// Project files are JSONC, as Rojo reads them: comments, trailing commas, loose names and single quotes
	write("commented.project.json", `// the dev place, "served"
{ name: 'Game "x"', /* a // tree */ "tree": { $className: "DataModel", "ReplicatedStorage": { Kit: { "$path": "src", }, }, }, }`);
	assert.deepEqual(rojoMounts(path.join(dir, "commented.project.json")), [{ kind: "mount", path: "ReplicatedStorage/Kit", value: path.join(dir, "src") }]);
	assert.equal(isDataModel(path.join(dir, "commented.project.json")), true);
	assert.deepEqual(parseJsonc(`{"a": "// 'kept', }", b: [1, -2.5e3, true, null,], 'c\\'d': 'e\\n'}`), { a: "// 'kept', }", b: [1, -2500, true, null], "c'd": "e\n" });
	for (const broken of ["{", "[1,,2]", "[,]", "{a b: 1}", "{} {}"]) assert.throws(() => parseJsonc(broken), undefined, broken);
	// (a node's children come by name, as Rojo builds the tree, whatever the file's order)
	assert.deepEqual(rojoMounts(path.join(dir, "game.project.json")), [
		{ kind: "instance", path: "ReplicatedStorage/Packages", value: "Folder" },
		{ kind: "mount", path: "ReplicatedStorage/Shared", value: path.join(dir, "src") },
		{ kind: "instance", path: "StarterGui/Hud", value: "ScreenGui" },
	]);

	// A $path to a project file, as Rojo builds it. A root that is a $path to a DataModel project, with a service
	// beside it (a code project and a separately synced world, combined by a root project), is that DataModel tree:
	// the referenced project's nodes first, their paths relative to its file, then the root's own
	const nested = path.join(dir, "nested");
	const writeProject = (file, tree) => write(path.join("nested", file), JSON.stringify({ name: path.basename(file, ".project.json"), tree }));
	write("nested/src/shared/init.luau", "return {}");
	write("nested/src/server/Main.server.luau", "print('server')");
	write("nested/world/map/Spawn.model.json", JSON.stringify({ className: "SpawnLocation" }));
	writeProject("default.project.json", { $className: "DataModel",
		ReplicatedStorage: { Shared: { $path: "src/shared" }, Remotes: { $className: "Folder" } }, ServerScriptService: { Server: { $path: "src/server" } } });
	writeProject("world/workspace.project.json", { $className: "Workspace", Map: { $path: "map" } });
	writeProject("game.project.json", { $path: "default.project.json", Workspace: { $path: "world/workspace.project.json" } });
	assert.deepEqual(rojoMounts(path.join(nested, "game.project.json")), [
		{ kind: "instance", path: "ReplicatedStorage/Remotes", value: "Folder" },
		{ kind: "mount", path: "ReplicatedStorage/Shared", value: path.join(nested, "src", "shared") },
		{ kind: "mount", path: "ServerScriptService/Server", value: path.join(nested, "src", "server") },
		{ kind: "mount", path: "Workspace/Map", value: path.join(nested, "world", "map") },
	]);
	writeProject("full.project.json", { $className: "DataModel",
		ReplicatedStorage: { Shared: { $path: "src/shared" }, Remotes: { $className: "Folder" } }, ServerScriptService: { Server: { $path: "src/server" } },
		Workspace: { $path: "world/workspace.project.json" } });
	assert.deepEqual(rojoMounts(path.join(nested, "full.project.json")), rojoMounts(path.join(nested, "game.project.json")), "the same tree written out");
	// A chain of project files is followed, and a model project at its end stays one
	write("nested/lib/inner/a.luau", "return 1");
	writeProject("lib/outer.project.json", { $path: "inner.project.json" });
	writeProject("lib/inner.project.json", { $path: "inner" });
	writeProject("chain.project.json", { $path: "lib/outer.project.json" });
	assert.deepEqual(rojoMounts(path.join(nested, "chain.project.json")), [{ kind: "mount", path: "ReplicatedStorage/chain", value: path.join(nested, "lib", "inner") }]);
	// The node's $className replaces only a Folder root
	writeProject("kit.project.json", { $className: "Folder", Handle: { $className: "Part" } });
	writeProject("tool.project.json", { $className: "Tool" });
	writeProject("classes.project.json", { $className: "DataModel", ReplicatedStorage: { Kit: { $className: "Model", $path: "kit.project.json" }, Tool: { $path: "tool.project.json" } } });
	assert.deepEqual(rojoMounts(path.join(nested, "classes.project.json")), [
		{ kind: "instance", path: "ReplicatedStorage/Kit", value: "Model" },
		{ kind: "instance", path: "ReplicatedStorage/Kit/Handle", value: "Part" },
		{ kind: "instance", path: "ReplicatedStorage/Tool", value: "Tool" },
	]);
	// Rojo's order of a node's children: by name, byte by byte in UTF-8 (code points), services too, whatever the file's
	// order; JavaScript's own order (integer-like keys first, UTF-16 units) is not it
	const folder = { $className: "Folder" };
	writeProject("order.project.json", { $className: "DataModel", Workspace: { Map: folder },
		ReplicatedStorage: { zNode: folder, "\u{1F600}": folder, _n: folder, "\uFF61": folder, ANode: folder, 9: folder, 10: folder } });
	assert.deepEqual(rojoMounts(path.join(nested, "order.project.json")).map(mount => mount.path),
		["10", "9", "ANode", "_n", "zNode", "\uFF61", "\u{1F600}"].map(name => `ReplicatedStorage/${name}`).concat("Workspace/Map"));
	// Refused: a child beside a DataModel root's $path that is no service, any other mix of classes, a cycle
	writeProject("lower.project.json", { $path: "default.project.json", lower: {} });
	writeProject("clash.project.json", { $className: "DataModel", ReplicatedStorage: { Kit: { $className: "Model", $path: "tool.project.json" } } });
	writeProject("cycle/a.project.json", { $className: "DataModel", ReplicatedStorage: { B: { $path: "b/b.project.json" } } });
	writeProject("cycle/b/b.project.json", { $path: "../a.project.json" });
	// (and globIgnorePaths a glob reader refuses, as rojo build 7.6.1 refuses them; ones it reads change no mount's text)
	const globbed = (file, globs) => write(path.join("nested", file), JSON.stringify({ name: "g", globIgnorePaths: globs, tree: { $className: "DataModel", ReplicatedStorage: { Shared: { $path: "src/shared" } } } }));
	globbed("badglob.project.json", ["**/*.spec.luau", "src/[a"]);
	globbed("globtext.project.json", "src");
	globbed("globbed.project.json", ["**/*.spec.luau", "src/shared/{a,b}/**"]);
	// (and an emitLegacyScripts that is no boolean, as rojo build 7.6.1 refuses it; false and null change no mount's text)
	const emitting = (file, value) => write(path.join("nested", file), JSON.stringify({ name: "e", emitLegacyScripts: value, tree: { $className: "DataModel", ReplicatedStorage: { Shared: { $path: "src/shared" } } } }));
	emitting("emitoff.project.json", false);
	emitting("emitnull.project.json", null);
	emitting("emittext.project.json", "no");
	const refused = {
		"lower.project.json": "lower at the top of a DataModel tree is not a service",
		"clash.project.json": `Kit has "$className": "Model" and a $path to tool.project.json, whose tree is a Tool: Rojo takes both only when the $path is a Folder`,
		"cycle/a.project.json": `the project files' $paths form a cycle (${["a.project.json", path.join("b", "b.project.json"), "a.project.json"].join(" -> ")}): a project can't include itself`,
		"badglob.project.json": "not a valid Rojo project (globIgnorePaths: error parsing glob 'src/[a': unclosed character class; missing ']')",
		"globtext.project.json": "not a valid Rojo project (globIgnorePaths: not a list of strings)",
		"emittext.project.json": "not a valid Rojo project (emitLegacyScripts is not a boolean)",
	};
	for (const [file, reason] of Object.entries(refused)) assert.throws(() => rojoMounts(path.join(nested, file)), { message: `${path.join(nested, file)}: ${reason}` });
	// emitLegacyScripts false and null change no mount's text, nor an instance's name: the classes a `.server` / `.client`
	// file gets are the engine's (one that is no boolean is refused above, by both readers). A folder's own
	// default.project.json of that kind is no project: the folder mounts as it is (the engine's nested_project), and one of
	// either setting names its scripts as any other.
	for (const file of ["emitoff", "emitnull"]) assert.deepEqual(rojoMounts(path.join(nested, `${file}.project.json`)), [{ kind: "mount", path: "ReplicatedStorage/Shared", value: path.join(nested, "src", "shared") }]);
	{
		for (const [kit, value] of [["off", false], ["on", true], ["bad", "no"]]) {
			write(`nested/kits/${kit}/default.project.json`, JSON.stringify({ name: `Kit-${kit}`, emitLegacyScripts: value, tree: { $path: "lib" } }));
			write(`nested/kits/${kit}/lib/Main.client.luau`, "print(1)");
			write(`nested/kits/${kit}/lib/Run/init.server.luau`, "print(1)");
		}
		const kits = [{ kind: "mount", path: "ReplicatedStorage/Kits", value: path.join(nested, "kits") }];
		const named = (kit, file) => instancePathOf(path.join(nested, "kits", kit, "lib", file), { mounts: kits })?.join(".");
		for (const kit of ["off", "on"]) {
			assert.equal(named(kit, "Main.client.luau"), `ReplicatedStorage.Kits.Kit-${kit}.Main`);
			assert.equal(named(kit, path.join("Run", "init.server.luau")), `ReplicatedStorage.Kits.Kit-${kit}.Run`);
		}
		assert.equal(named("bad", "Main.client.luau"), "ReplicatedStorage.Kits.bad.lib.Main");
	}

	// `$properties` and `$attributes` change no mount's text (the engine gives them to the instances: the emulator's
	// rojo_tests.rs); a project whose values Rojo can't parse is refused in the engine's words, as rojo build 7.6.1 refuses it
	// (they join `refused`, which r-interface is checked against too). A folder's own default.project.json of that kind is no
	// project: the folder mounts as it is (the engine's nested_project).
	const valued = (file, tree) => write(path.join("nested", file), JSON.stringify({ name: "v", tree: { $className: "DataModel", ...tree } }));
	valued("values.project.json", { Workspace: { $properties: { Gravity: 100 } }, ReplicatedStorage: { Shared: { $path: "src/shared", $properties: { Tags: ["a"] }, $attributes: { n: 1 } }, Kit: { $className: "Folder", $properties: { Size: { UDim2: [[0, 1], [0, 2]] } } } } });
	valued("valuesnot.project.json", { ReplicatedStorage: { Shared: { $path: "src/shared", $properties: 5 } } });
	valued("valuesnull.project.json", { ReplicatedStorage: { Shared: { $path: "src/shared", $attributes: { n: null } } } });
	valued("valuesarray.project.json", { ReplicatedStorage: { Shared: { $path: "src/shared", $properties: { Text: "a", Size: [[0, 1], [0, 2]] } } } });
	assert.deepEqual(rojoMounts(path.join(nested, "values.project.json")), [{ kind: "instance", path: "ReplicatedStorage/Kit", value: "Folder" }, { kind: "mount", path: "ReplicatedStorage/Shared", value: path.join(nested, "src", "shared") }]);
	for (const [file, reason] of [
		["valuesnot", "Shared's $properties is not an object"],
		["valuesnull", "Shared's $attributes: n: data did not match any variant of untagged enum UnresolvedValue"],
		["valuesarray", "Shared's $properties: Size: data did not match any variant of untagged enum UnresolvedValue"],
	]) {
		refused[`${file}.project.json`] = `not a valid Rojo project (Failed to deserialize JSON: ${reason})`;
		const project = path.join(nested, `${file}.project.json`);
		assert.throws(() => rojoMounts(project), { message: `${project}: ${refused[`${file}.project.json`]}` });
	}
	{
		for (const [kit, values] of [["good", { Tags: ["k"] }], ["bad", 5]]) {
			write(`nested/valued/${kit}/default.project.json`, JSON.stringify({ name: `Kit-${kit}`, tree: { $path: "lib", $properties: values } }));
			write(`nested/valued/${kit}/lib/Main.client.luau`, "print(1)");
		}
		const kits = [{ kind: "mount", path: "ReplicatedStorage/Valued", value: path.join(nested, "valued") }];
		const named = kit => instancePathOf(path.join(nested, "valued", kit, "lib", "Main.client.luau"), { mounts: kits })?.join(".");
		assert.equal(named("good"), "ReplicatedStorage.Valued.Kit-good.Main");
		assert.equal(named("bad"), "ReplicatedStorage.Valued.bad.lib.Main");
	}
	// A node whose optional $path is missing: with a $className (or as a place's own instance) it is still built, with its
	// children; with neither it is left out with its children (rojo build 7.6.1; the engine from d58e8b93 on, which
	// r-interface rojo-mounts is checked against below)
	writeProject("optional.project.json", { $className: "DataModel",
		ReplicatedStorage: {
			Kept: { $className: "Folder", $path: { optional: "nowhere" }, Inner: { $className: "Model" } },
			Gone: { $path: { optional: "nowhere" }, Lost: { $className: "Folder" } },
			Shared: { $path: "src/shared" },
		},
		StarterPlayer: { StarterPlayerScripts: { $path: { optional: "nowhere" }, Boot: { $className: "Folder" } } } });
	assert.deepEqual(rojoMounts(path.join(nested, "optional.project.json")), [
		{ kind: "instance", path: "ReplicatedStorage/Kept", value: "Folder" },
		{ kind: "instance", path: "ReplicatedStorage/Kept/Inner", value: "Model" },
		{ kind: "mount", path: "ReplicatedStorage/Shared", value: path.join(nested, "src", "shared") },
		{ kind: "instance", path: "StarterPlayer/StarterPlayerScripts/Boot", value: "Folder" },
	]);

	// A Wally package's own default.project.json (not a DataModel) gives way to the one DataModel project beside it that
	// mounts the story (native/src/rojo.rs project_for_source); with two, it stays and the line names them
	if (!process.env.R_INTERFACE_PROJECT) {
		const tree = (name, value) => write(`package/${name}`, JSON.stringify(value));
		const dev = { $className: "DataModel", ReplicatedStorage: { Packages: { $path: "Packages", Kit: { $path: "src" } } } };
		tree("default.project.json", { name: "Kit", tree: { $path: "src" } });
		tree("dev.project.json", { name: "dev", tree: dev });
		write("package/Packages/Signal.lua", "return {}");
		write("package/src/Components/Thing.story.lua", "return {}");
		const packageDir = fs.realpathSync.native(path.join(dir, "package"));
		const story = path.join(packageDir, "src", "Components", "Thing.story.lua");
		const args = { story };
		const note = detectRojoProject(args, path.join(dir, "elsewhere"));
		assert.equal(args.rojo, path.join(packageDir, "dev.project.json"));
		assert.equal(note, `r-interface: Rojo project ${args.rojo} (found beside the story; default.project.json beside it is the package's own tree, not a DataModel, and this is the one DataModel project there that mounts Thing.story.lua; --rojo picks another): mounted ReplicatedStorage.Packages, ReplicatedStorage.Packages.Kit`);
		tree("play.project.json", { name: "play", tree: dev });
		const both = { story };
		assert.match(detectRojoProject(both, path.join(dir, "elsewhere")), /several DataModel projects beside it mount Thing\.story\.lua \(dev\.project\.json, play\.project\.json\); --rojo picks another\): mounted ReplicatedStorage\.Kit$/);
		assert.equal(both.rojo, path.join(packageDir, "default.project.json"));
		assert.ok(isDataModel(path.join(packageDir, "dev.project.json")) && !isDataModel(path.join(packageDir, "default.project.json")));
	}

	// native/src/rojo.rs gives the same mounts as cli/rojo.mjs (`r-interface rojo-mounts`), in the same order, and refuses
	// the same projects with the same reasons
	{
		const { ensureEngine } = await import("../../cli/engine.mjs");
		const engine = await ensureEngine();
		const example = path.join(root, "examples", "rojo-wally", "default.project.json");
		const projects = [[path.join(dir, "plugin.project.json")], [path.join(dir, "plugin.project.json"), "ServerStorage/P"], [path.join(dir, "game.project.json")], [example],
			...["game", "full", "chain", "classes", "order", "globbed", "emitoff", "emitnull", "values", "optional"].map(name => [path.join(nested, `${name}.project.json`)])];
		for (const [file, at] of projects) {
			const result = spawnSync(engine, ["rojo-mounts", file, ...(at ? ["--rojo-at", at] : [])], { encoding: "utf8", windowsHide: true });
			assert.equal(result.status, 0, result.stderr);
			assert.deepEqual(JSON.parse(result.stdout), rojoMounts(file, { at }), `${path.basename(file)} ${at || ""}`);
		}
		for (const [file, reason] of Object.entries(refused)) {
			const result = spawnSync(engine, ["rojo-mounts", path.join(nested, file)], { encoding: "utf8", windowsHide: true });
			assert.equal(result.status, 1, result.stderr);
			assert.equal(result.stderr.trim(), `r-interface rojo-mounts: ${path.join(nested, file)}: ${reason}`);
		}
	}

	// `r-interface render --json`: stdout is exactly one JSON document
	const render = (...extra) => {
		const result = spawnSync(process.execPath, ["cli/r-interface.mjs", "render", "--rojo", path.join(dir, "plugin.project.json"), "--viewport", "600x450@physical", "--no-png", "--offline", "--json", ...extra],
			{ cwd: root, encoding: "utf8", windowsHide: true, env: { ...process.env, R_INTERFACE_STATE_DIR: path.join(dir, "state"), R_INTERFACE_NO_SERVICE: "1" } });
		assert.equal(result.status, 0, result.stderr);
		const summary = JSON.parse(result.stdout);
		assert.equal(result.stdout.trim().split("\n").length, 1);
		assert.equal(summary.status, "ok", summary.failure);
		assert.deepEqual([summary.viewport.width, summary.viewport.height], [400, 300]);
		const scene = JSON.parse(fs.readFileSync(path.join(summary.out, "scene.json"), "utf8"));
		return { summary, scene, text: name => scene.nodes.find(node => node.name === name)?.props?.text };
	};
	const story = render("--story", path.join(dir, "stories/App.story.luau"), "--out", path.join(dir, "out/story"));
	assert.equal(story.text("Title"), "Story");
	assert.deepEqual(treeLines(story.summary.out, { filter: "Title" }).map(line => line.trim().split(" ").slice(0, 3).join(" ")),
		["ScreenGui RInterfaceStory [0,", "Frame StoryTarget [0,", "* TextLabel Title"]);
	const fixture = render("--fixture", path.join(dir, "stories/fixture.luau"), "--controls", '{"Title": "Controlled"}', "--out", path.join(dir, "out/fixture"));
	assert.equal(fixture.text("Title"), "Controlled");
	const widget = render("--story", path.join(dir, "stories/Widget.story.luau"), "--plugin", '{"Theme": "Dark"}', "--out", path.join(dir, "out/widget"));
	assert.equal(widget.scene.nodes.find(node => node.class === "DockWidgetPluginGui")?.visible, true);
	assert.equal(widget.text("Title"), "Setting Dark");

	// --git-ref: the committed story and sources, not the working tree's edits
	const git = (...args) => spawnSync("git", ["-C", dir, "-c", "user.name=r-interface", "-c", "user.email=r-interface@localhost", ...args], { encoding: "utf8", windowsHide: true });
	if (git("init", "-q").status === 0 && git("add", "-A").status === 0 && git("commit", "-qm", "base").status === 0) {
		write("stories/App.story.luau", fs.readFileSync(path.join(dir, "stories/App.story.luau"), "utf8").replace('"Story"', '"Edited"'));
		assert.equal(render("--story", path.join(dir, "stories/App.story.luau"), "--out", path.join(dir, "out/now")).text("Title"), "Edited");
		const before = render("--story", path.join(dir, "stories/App.story.luau"), "--git-ref", "HEAD", "--out", path.join(dir, "out/before"));
		assert.equal(before.text("Title"), "Story");
		assert.ok(before.summary.gitRef.commits[0].dir.startsWith(path.join(dir, "state", "git-refs")));
		// (the project's own files: the state dir is in the project's folder here, so the base commit holds the module
		// store's journal, which every run that compiles a module appends to)
		assert.match(git("status", "--short", "--untracked-files=no", "--", ".", ":(exclude)state").stdout, /^ M stories\/App\.story\.luau\s*$/);

		// `r-interface diff` (through the Node CLI to the binary): the committed story before, the edited one after, the label's change named and its
		// pixels counted; a folder git ignores that the project maps (an installed package) comes from the working tree
		const cli =(...extra) => spawnSync(process.execPath, ["cli/r-interface.mjs", ...extra],
			{ cwd: root, encoding: "utf8", windowsHide: true, env: { ...process.env, R_INTERFACE_STATE_DIR: path.join(dir, "state"), R_INTERFACE_NO_SERVICE: "1" } });
		const diffed = cli("diff", "--git-ref", "HEAD", "--rojo", path.join(dir, "plugin.project.json"), "--story", path.join(dir, "stories/App.story.luau"),
			"--viewport", "600x450@physical", "--offline", "--json", "--out", path.join(dir, "out/diff"));
		assert.equal(diffed.status, 0, diffed.stderr);
		assert.equal(diffed.stdout.trim().split("\n").length, 1);
		const result = JSON.parse(diffed.stdout);
		assert.deepEqual([result.before.status, result.after.status], ["ok", "ok"]);
		assert.ok(result.before.gitRef.commits[0].dir.startsWith(path.join(dir, "state", "git-refs")), JSON.stringify(result.before.gitRef));
		assert.ok(result.changes.some(change => change.startsWith("~ ") && change.includes('text="Story"') && change.includes('text="Edited"')), result.changes.join("\n"));
		assert.ok(result.pixels.changed > 0 && result.pixels.changed < result.pixels.total, result.pixels.message);
		assert.ok(fs.existsSync(path.join(dir, "out/diff/diff.png")) && fs.existsSync(path.join(dir, "out/diff/before/summary.json")));
		// `sequence` and `record` run the commit too: the frame is the committed label's, and the harness requires the committed file
		const shot = (name, ...extra) => {
			const run = cli("sequence", "--rojo", path.join(dir, "plugin.project.json"), "--story", path.join(dir, "stories/App.story.luau"), "--viewport", "300x200", "--scale", "1", "--frames", "1",
				"--no-video", "--offline", "--json", "--out", path.join(dir, "out", name), ...extra);
			assert.equal(run.status, 0, run.stderr);
			return { summary: JSON.parse(run.stdout), png: fs.readFileSync(path.join(dir, "out", name, "frames", "00000.png")) };
		};
		const [editedShot, committedShot] = [shot("seq-now"), shot("seq-before", "--git-ref", "HEAD")];
		assert.equal(editedShot.summary.gitRef, undefined);
		assert.ok(committedShot.summary.gitRef.commits[0].dir.startsWith(path.join(dir, "state", "git-refs")));
		assert.ok(!committedShot.png.equals(editedShot.png), "the committed label, not the edited one");
		write("harness.luau", `return function(Context)
	require(game:GetService("ReplicatedStorage").MyPlugin.App)
end
`);
		const source = fs.readFileSync(path.join(dir, "src/App.luau"), "utf8");
		write("src/App.luau", `error("the edited file")\n${source}`);
		const recorded = (name, ...extra) => cli("record", "--harness", path.join(dir, "harness.luau"), "--rojo", path.join(dir, "plugin.project.json"), "--seconds", "0.1", "--offline", "--out", path.join(dir, "out", name), ...extra);
		const [editedRecord, committedRecord] = [recorded("rec-now"), recorded("rec-before", "--git-ref", "HEAD")];
		write("src/App.luau", source);
		assert.equal(JSON.parse(editedRecord.stdout).status, "error", editedRecord.stderr);
		assert.equal(committedRecord.status, 0, committedRecord.stderr);
		assert.ok(JSON.parse(committedRecord.stdout).gitRef.commits[0].dir.startsWith(path.join(dir, "state", "git-refs")));
		for (const command of ["render", "sequence"]) {
			const bare = cli(command, "--story", path.join(dir, "stories/App.story.luau"), "--git-ref");
			assert.equal(bare.status, 64, bare.stderr);
			assert.match(bare.stderr, /--git-ref needs a commit, a branch or a tag/);
		}
		write(".gitignore", "Packages/\n");
		write("packages.project.json", JSON.stringify({ name: "Packages", tree: { $className: "DataModel",
			ReplicatedStorage: { MyPlugin: { $path: "src" }, Packages: { $path: "Packages" } } } }));
		write("stories/Lib.story.luau", `local Lib = require(game:GetService("ReplicatedStorage").Packages.Lib)
return function(Target) local Label = Instance.new("TextLabel"); Label.Name = "Title"; Label.Text = Lib; Label.Parent = Target end
`);
		assert.equal(git("add", "-A").status, 0);
		assert.equal(git("commit", "-qm", "packages").status, 0);
		write("Packages/Lib.luau", 'return "installed"');
		const packages = cli("diff", "--git-ref", "HEAD", "--rojo", path.join(dir, "packages.project.json"), "--story", path.join(dir, "stories/Lib.story.luau"),
			"--no-png", "--offline", "--json", "--out", path.join(dir, "out/packages"));
		assert.equal(packages.status, 0, packages.stderr);
		assert.match(packages.stderr, /Packages does not exist at [0-9a-f]{10}; using the working tree's/);
		assert.equal(JSON.parse(packages.stdout).before.status, "ok");

		// `r-interface sweep` (through the Node CLI to the binary): the stories beside the Rojo project, each in a process of its own, reported (the
		// filter leaves out the copy --git-ref extracted into the state dir, which is in the project's folder here); every
		// story is clean, so it exits 0
		const swept =cli("sweep", "--rojo", path.join(dir, "plugin.project.json"), "--filter", path.join(dir, "stories", "App.story"), "--no-png", "--offline", "--jobs", "2", "--out", path.join(dir, "out/sweep"));
		assert.equal(swept.status, 0, swept.stderr);
		assert.equal(JSON.parse(swept.stdout).stories, 1);
		const report = JSON.parse(fs.readFileSync(path.join(dir, "out/sweep/report.json"), "utf8"));
		assert.deepEqual([report.records.length, report.records[0].status, report.records[0].clean], [1, "ok", true]);
		assert.ok(report.records[0].story.endsWith("stories/App.story.luau") && fs.existsSync(path.join(dir, "out/sweep", report.records[0].out, "summary.json")));
		assert.match(fs.readFileSync(path.join(dir, "out/sweep/summary.md"), "utf8"), /^# Story sweep\n/);

		// A story that fails makes the sweep exit 1, with the headline on stdout and report.json, summary.md and every
		// story's output written as for a clean sweep: the exit code agrees with the report's clean count, and `r-interface sweep`
		// hands on r-interface's code
		write("stories/Broken.story.luau", `return function(Target)
	local Label = Instance.new("TextLabel")
	Label.Name = "Partial"
	Label.Parent = Target
	error("broken on purpose")
end
`);
		const unclean = cli("sweep", "--rojo", path.join(dir, "plugin.project.json"), "--filter", `${path.join(dir, "stories", "App.story")}|${path.join(dir, "stories", "Broken.story")}`,
			"--no-png", "--offline", "--jobs", "2", "--out", path.join(dir, "out/sweep-unclean"));
		assert.equal(unclean.status, 1, unclean.stderr);
		const headline = JSON.parse(unclean.stdout);
		assert.deepEqual([headline.stories, headline.clean], [2, 1], unclean.stdout);
		const uncleanReport = JSON.parse(fs.readFileSync(path.join(dir, "out/sweep-unclean/report.json"), "utf8"));
		assert.deepEqual([uncleanReport.totals.stories, uncleanReport.totals.clean], [2, 1]);
		assert.deepEqual(uncleanReport.records.map(record => [path.basename(record.story), record.clean]), [["App.story.luau", true], ["Broken.story.luau", false]]);
		assert.match(uncleanReport.records[1].failure || uncleanReport.records[1].errors.join("\n"), /broken on purpose/, JSON.stringify(uncleanReport.records[1]));
		assert.ok(uncleanReport.records.every(record => fs.existsSync(path.join(dir, "out/sweep-unclean", record.out, "summary.json"))));
		assert.match(fs.readFileSync(path.join(dir, "out/sweep-unclean/summary.md"), "utf8"), /^# Story sweep\n/);
	}
	fs.rmSync(dir, { recursive: true, force: true });
	console.log("CLI project options: PASS (rojo, $path to project files at and below the root, native rojo parity, outside stories, fixture controls, @physical, --json, --git-ref, diff, sweep and its exit code, --plugin, tree ancestry)");
}

// Render diagnostics (cli/diagnostics.mjs): AutomaticSize-culled rows, wrapped lines a short box drops,
// glyphs no font has, script output in the summary, and paths through names holding dots.
diagnostics: {
	const { nodePaths } = await import("../../cli/diagnostics.mjs");
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-cli-diag-"));
	fs.writeFileSync(path.join(dir, "diag.luau"), `return function(Target)
	print("hello")
	warn("careful")
	local Holder = Instance.new("Frame")
	Holder.Name = "Holder"
	Holder.Size = UDim2.fromOffset(200, 60)
	Holder.ClipsDescendants = true
	Holder.Parent = Target
	Instance.new("UIListLayout").Parent = Holder
	for i = 1, 4 do
		local Row = Instance.new("Frame")
		Row.Name = "Row" .. i
		Row.Size = UDim2.new(1, 0, 0, 0)
		Row.AutomaticSize = Enum.AutomaticSize.Y
		Row.Parent = Holder
		local Label = Instance.new("TextLabel")
		Label.Size = UDim2.fromOffset(180, 25)
		Label.Parent = Row
	end
	local Wrapped = Instance.new("TextLabel")
	Wrapped.Name = "Wrapped"
	Wrapped.Position = UDim2.fromOffset(250, 10)
	Wrapped.Size = UDim2.fromOffset(120, 30)
	Wrapped.TextWrapped = true
	Wrapped.TextSize = 14
	Wrapped.Text = "This is a long sentence that wraps over several lines and cannot fit"
	Wrapped.Parent = Target
	local Dotted = Instance.new("Frame")
	Dotted.Name = "Item.Name"
	Dotted.Position = UDim2.fromOffset(250, 110)
	Dotted.Size = UDim2.fromOffset(100, 30)
	Dotted.Parent = Target
	local Arrow = Instance.new("TextLabel")
	Arrow.Name = "Arrow"
	Arrow.Size = UDim2.fromScale(1, 1)
	Arrow.Text = "Sort \\u{25BE}"
	Arrow.Parent = Dotted
	-- a clip that takes its parent's turn back round another centre is upright but moved: Beside lies above it
	local Turned = Instance.new("Frame")
	Turned.Name = "Turned"
	Turned.Position = UDim2.fromOffset(300, 150)
	Turned.Size = UDim2.fromOffset(40, 40)
	Turned.Rotation = 90
	Turned.Parent = Target
	local Moved = Instance.new("Frame")
	Moved.Name = "Moved"
	Moved.Size = UDim2.fromOffset(20, 20)
	Moved.Rotation = -90
	Moved.ClipsDescendants = true
	Moved.Parent = Turned
	local Beside = Instance.new("Frame")
	Beside.Name = "Beside"
	Beside.Position = UDim2.fromOffset(5, -15)
	Beside.Size = UDim2.fromOffset(10, 10)
	Beside.Parent = Moved
end
`);
	const result = spawnSync(process.execPath, ["cli/r-interface.mjs", "render", "--fixture", path.join(dir, "diag.luau"), "--viewport", "400x200", "--no-png", "--offline", "--json", "--out", path.join(dir, "out")],
		{ cwd: root, encoding: "utf8", windowsHide: true, env: { ...process.env, R_INTERFACE_STATE_DIR: path.join(dir, "state"), R_INTERFACE_NO_SERVICE: "1" } });
	assert.equal(result.status, 0, result.stderr);
	const summary = JSON.parse(result.stdout);
	assert.deepEqual(JSON.parse(fs.readFileSync(path.join(dir, "out", "summary.json"), "utf8")).culled, summary.culled);
	// Rows 3 and 4 (centres below the 60 px clip) and their labels
	assert.equal(summary.culled.count, 3);
	assert.equal(summary.culled.nodes, 5);
	assert.match(summary.culled.examples[0], /Holder\.Row3 \(AutomaticSize/);
	assert.match(summary.culled.examples[2], /Turned\.Moved\.Beside \(outside its clip\)/);
	assert.equal(summary.textLinesDropped.count, 1);
	assert.match(summary.textLinesDropped.examples[0], /\.Wrapped \(\d+ of \d+ lines dropped\)/);
	assert.equal(summary.missingGlyphs.length, 1);
	// Naming the character reads the font with opentype.js: a checkout without its packages installed (a
	// fresh worktree) reports the count alone, and this says so instead of failing on the name
	let named = true;
	try {
		createRequire(import.meta.url).resolve("opentype.js");
	} catch {
		named = false;
	}
	if (!named) {
		assert.equal(summary.missingGlyphs[0].code, null);
		assert.match(result.stderr, /r-interface: missing glyphs: glyphs in /);
		fs.rmSync(dir, { recursive: true, force: true });
		console.log("CLI render diagnostics: SKIPPED the missing glyph's name and the checks after it: opentype.js is not installed here (run npm install); culled rows, dropped lines and the glyph count passed");
		break diagnostics;
	}
	assert.equal(summary.missingGlyphs[0].code, "U+25BE");
	assert.equal(summary.missingGlyphs[0].paths[0], 'CoreGui.RInterfaceStory.StoryTarget["Item.Name"].Arrow');
	assert.deepEqual(summary.output, { total: 2, lines: ["print: hello", "warn: careful"] });
	assert.match(result.stderr, /r-interface: culled: 3 \(5 nodes;/);
	assert.match(result.stderr, /r-interface: text lines dropped: 1/);
	assert.match(result.stderr, /r-interface: missing glyphs: '▾' U\+25BE in /);
	assert.match(result.stderr, /r-interface: {3}print: hello/);

	const out = path.join(dir, "out");
	const tree = treeLines(out).join("\n");
	assert.match(tree, /Frame Row3 .*\[culled, not drawn: AutomaticSize, centre outside clip\]/);
	assert.match(tree, /Frame Beside .*\[culled, not drawn: outside its clip\]/);
	assert.match(tree, /TextLabel Wrapped .*\[\d+ wrapped lines? dropped/);
	assert.match(tree, /TextLabel Arrow .*\[missing glyph '▾' U\+25BE in /);
	assert.match(tree, /Frame "Item\.Name" /);
	// Dotted names: the quoted form and the plain one both match
	for (const filter of ['["Item.Name"].Arrow', "Item.Name.Arrow"]) {
		assert.ok(treeLines(out, { filter }).some(line => line.includes("* TextLabel Arrow")), filter);
	}
	const scene = JSON.parse(fs.readFileSync(path.join(out, "scene.json"), "utf8"));
	const paths = nodePaths(scene.nodes);
	assert.equal(paths.get(scene.nodes.find(node => node.name === "Arrow").id), 'CoreGui.RInterfaceStory.StoryTarget["Item.Name"].Arrow');
	assert.equal(paths.get(scene.nodes.find(node => node.name === "Wrapped").id), "CoreGui.RInterfaceStory.StoryTarget.Wrapped");
	const nodeJson = spawnSync(process.execPath, ["cli/inspect.mjs", "node", out, '["Item.Name"].Arrow'], { cwd: root, encoding: "utf8", windowsHide: true });
	const [arrow] = JSON.parse(nodeJson.stdout);
	assert.equal(arrow.unambiguousPath, 'CoreGui.RInterfaceStory.StoryTarget["Item.Name"].Arrow');
	assert.match(arrow.diagnostics[0], /^missing glyph/);
	fs.rmSync(dir, { recursive: true, force: true });
	console.log("CLI render diagnostics: PASS (culled rows, dropped lines, missing glyphs, script output, dotted paths)");
}

// A button whose font has no face to draw with (no Studio fonts: here a frozen font set with nothing in it, as
// R_INTERFACE_FONT_ROOT names one) draws no text, and the render says so instead of reporting nothing missing: the family
// in summary.missingFonts (the scene's diagnostics.unavailableFonts), a "missing fonts" line on stderr and the
// button's note in `inspect`. The status stays ok, as with missing glyphs.
noFonts: {
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-cli-nofonts-"));
	fs.mkdirSync(path.join(dir, "fonts"));
	fs.writeFileSync(path.join(dir, "button.luau"), `return function(Target)
	local Button = Instance.new("TextButton")
	Button.Name = "Play"
	Button.Size = UDim2.fromOffset(200, 50)
	Button.Text = "Play"
	Button.Parent = Target
end
`);
	const out = path.join(dir, "out");
	const result = spawnSync(process.execPath, ["cli/r-interface.mjs", "render", "--fixture", path.join(dir, "button.luau"), "--viewport", "400x200", "--no-png", "--offline", "--json", "--out", out],
		{ cwd: root, encoding: "utf8", windowsHide: true, env: { ...process.env, R_INTERFACE_STATE_DIR: path.join(dir, "state"), R_INTERFACE_NO_SERVICE: "1", R_INTERFACE_FONT_ROOT: path.join(dir, "fonts") } });
	assert.equal(result.status, 0, result.stderr);
	const summary = JSON.parse(result.stdout);
	assert.equal(summary.status, "ok");
	const scene = JSON.parse(fs.readFileSync(path.join(out, "scene.json"), "utf8"));
	const unavailable = scene.diagnostics.unavailableFonts;
	assert.ok(Array.isArray(unavailable) && unavailable.length > 0, JSON.stringify(scene.diagnostics));
	for (const family of unavailable) assert.ok(summary.missingFonts.includes(family), `${family} in ${JSON.stringify(summary.missingFonts)}`);
	assert.deepEqual(JSON.parse(fs.readFileSync(path.join(out, "summary.json"), "utf8")).missingFonts, summary.missingFonts);
	assert.match(result.stderr, /r-interface: missing fonts: .*rbxasset:\/\/fonts\/families\//);
	assert.match(treeLines(out).join("\n"), /TextButton Play .*\[text not drawn: no face of its font/);
	fs.rmSync(dir, { recursive: true, force: true });
	console.log("CLI render without fonts: PASS (the button's font in missingFonts, on stderr and in its note)");
}

// A story whose StyleLink has no StyleSheet (its project mounts no sheet) and whose image does not load draws without
// both, and the render says why: summary.styleLinks and a "style:" line on stderr naming the link, and a "missing images:"
// line naming the image and its reason. The status stays ok: nothing raised.
styleLinks: {
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-cli-stylelinks-"));
	fs.writeFileSync(path.join(dir, "bar.luau"), `return function(Target)
	local Bar = Instance.new("Frame")
	Bar.Name = "Bar"
	Bar.Parent = Target
	local Link = Instance.new("StyleLink")
	Link.Name = "Theme"
	Link.StyleSheet = game:GetService("ReplicatedStorage"):FindFirstChild("Styles")
	Link.Parent = Bar
	local Icon = Instance.new("ImageLabel")
	Icon.Size = UDim2.fromOffset(24, 24)
	Icon.Image = "rbxassetid://1"
	Icon.Parent = Bar
end
`);
	const out = path.join(dir, "out");
	const result = spawnSync(process.execPath, ["cli/r-interface.mjs", "render", "--fixture", path.join(dir, "bar.luau"), "--no-snapshots", "--viewport", "400x200", "--offline", "--json", "--out", out],
		{ cwd: root, encoding: "utf8", windowsHide: true, env: { ...process.env, R_INTERFACE_STATE_DIR: path.join(dir, "state"), R_INTERFACE_NO_SERVICE: "1" } });
	assert.equal(result.status, 0, result.stderr);
	const summary = JSON.parse(result.stdout);
	assert.equal(summary.status, "ok");
	assert.deepEqual(summary.styleLinks, ["StyleLink CoreGui.RInterfaceStory.StoryTarget.Bar.Theme has no StyleSheet, so it styles nothing"]);
	assert.match(result.stderr, /r-interface: style: StyleLink CoreGui\.RInterfaceStory\.StoryTarget\.Bar\.Theme has no StyleSheet, so it styles nothing/);
	assert.match(result.stderr, /r-interface: missing images: rbxassetid:\/\/1 \(\S[^)]*\)/);
	fs.rmSync(dir, { recursive: true, force: true });
	console.log("CLI render of what a story draws without: PASS (a StyleLink with no StyleSheet and an image that failed, each on stderr)");
}

// A rounded bar wider than a texture can be (9255 x 5 px under a UICorner, as a progress bar on a wide screen) is drawn
// where it shows. A render that draws no picture (here a viewport wider than a texture) fails: exit 2, status "error",
// the drawing error as its failure and on stderr, no png in its summary, and no render.png (an earlier one is removed).
{
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-cli-wide-"));
	fs.writeFileSync(path.join(dir, "bar.luau"), `return function(Target)
	local Bar = Instance.new("Frame")
	Bar.Name = "Bar"
	Bar.Position = UDim2.fromOffset(-200, 100)
	Bar.Size = UDim2.fromOffset(9255, 5)
	Bar.BackgroundColor3 = Color3.new(0, 0, 0)
	Bar.BackgroundTransparency = 0.45
	Bar.Parent = Target
	local Corner = Instance.new("UICorner")
	Corner.CornerRadius = UDim.new(0, 2.5)
	Corner.Parent = Bar
end
`);
	const out = path.join(dir, "out");
	const render = viewport => spawnSync(process.execPath, ["cli/r-interface.mjs", "render", "--fixture", path.join(dir, "bar.luau"), "--viewport", viewport, "--scale", "1", "--offline", "--json", "--out", out],
		{ cwd: root, encoding: "utf8", windowsHide: true, env: { ...process.env, R_INTERFACE_STATE_DIR: path.join(dir, "state"), R_INTERFACE_NO_SERVICE: "1" } });
	const drawn = render("400x200");
	assert.equal(drawn.status, 0, drawn.stderr);
	const summary = JSON.parse(drawn.stdout);
	assert.equal(summary.status, "ok", summary.failure);
	assert.deepEqual(summary.renderErrors, []);
	assert.equal(summary.png, path.join(out, "render.png"));
	const png = PNG.sync.read(fs.readFileSync(summary.png));
	const pixel = (x, y) => [...png.data.subarray((y * png.width + x) * 4, (y * png.width + x) * 4 + 4)].join();
	// Rows 100 to 104 are the bar's across the picture, to its right edge; the rows beside it the background's
	for (const x of [0, 200, 399]) {
		assert.notEqual(pixel(x, 102), pixel(x, 50), `the bar at ${x}, 102`);
		assert.equal(pixel(x, 106), pixel(x, 50), `the background at ${x}, 106`);
	}

	const failed = render("9000x10");
	assert.equal(failed.status, 2, failed.stderr);
	const failure = JSON.parse(failed.stdout);
	assert.equal(failure.status, "error");
	assert.match(failure.failure, /^drawing failed: .*Invalid texture extent 9000x10/);
	assert.match(failure.renderErrors.join("\n"), /Invalid texture extent 9000x10/);
	assert.equal(failure.png, null);
	assert.deepEqual(JSON.parse(fs.readFileSync(path.join(out, "summary.json"), "utf8")).png, null);
	assert.ok(!fs.existsSync(path.join(out, "render.png")), "the earlier render.png is gone");
	assert.match(failed.stderr, /r-interface: drawing failed, no render\.png: .*Invalid texture extent 9000x10/);
	fs.rmSync(dir, { recursive: true, force: true });
	console.log("CLI wide rounded bar: PASS (drawn where it shows; a render without a picture exits 2 with status error and no png)");
}

// `inspect crop`: the node the query names before nodes whose path only contains it, one inside the image
// before one outside, and a node wholly outside the image is an error naming its rect, not an empty PNG.
{
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-cli-crop-"));
	fs.writeFileSync(path.join(dir, "crop.luau"), `return function(Target)
	local Strip = Instance.new("Frame")
	Strip.Name = "Strip"
	Strip.Size = UDim2.fromOffset(400, 40)
	Strip.Parent = Target
	local List = Instance.new("UIListLayout")
	List.FillDirection = Enum.FillDirection.Horizontal
	List.SortOrder = Enum.SortOrder.LayoutOrder
	List.Parent = Strip
	for i = 14, 1, -1 do
		local Item = Instance.new("Frame")
		Item.Name = "Item" .. i
		Item.LayoutOrder = i
		Item.Size = UDim2.fromOffset(40, 40)
		Item.Parent = Strip
	end
	for _, Spec in { { "Far", 1000 }, { "Near", 100 } } do
		local Holder = Instance.new("Frame")
		Holder.Name = Spec[1]
		Holder.Position = UDim2.fromOffset(Spec[2], 100)
		Holder.Size = UDim2.fromOffset(60, 60)
		Holder.Parent = Target
		local Badge = Instance.new("Frame")
		Badge.Name = "Badge"
		Badge.Size = UDim2.fromOffset(20, 20)
		Badge.Parent = Holder
	end
	for Index, Name in { "Row:1 (Two) <a/b\\\\c|d?e*f>", "H:One" } do
		local Row = Instance.new("Frame")
		Row.Name = Name
		Row.Position = UDim2.fromOffset(200 + Index * 50, 100)
		Row.Size = UDim2.fromOffset(40, 40)
		Row.Parent = Target
	end
end
`);
	const out = path.join(dir, "out");
	const result = spawnSync(process.execPath, ["cli/r-interface.mjs", "render", "--fixture", path.join(dir, "crop.luau"), "--viewport", "400x200", "--no-png", "--offline", "--json", "--out", out],
		{ cwd: root, encoding: "utf8", windowsHide: true, env: { ...process.env, R_INTERFACE_STATE_DIR: path.join(dir, "state"), R_INTERFACE_NO_SERVICE: "1" } });
	assert.equal(result.status, 0, result.stderr);
	const scene = JSON.parse(fs.readFileSync(path.join(out, "scene.json"), "utf8"));
	const { width, height, scale = 1 } = scene.viewport;
	fs.writeFileSync(path.join(out, "render.png"), PNG.sync.write(new PNG({ width: Math.round(width * scale), height: Math.round(height * scale) })));
	// The scene lists the substring-only and off-image matches first, so taking the first match fails
	const index = name => scene.nodes.findIndex(node => String(node.path).endsWith(name));
	assert.ok(index(".Strip.Item14") < index(".Strip.Item10") && index(".Strip.Item10") < index(".Strip.Item1"));
	assert.ok(index(".Far.Badge") < index(".Near.Badge"));
	const crop = (query, file) => spawnSync(process.execPath, ["cli/inspect.mjs", "crop", out, query, "--zoom", "1", "--out", path.join(dir, file)], { cwd: root, encoding: "utf8", windowsHide: true });
	for (const [query, file, expected] of [["Item1", "item1.png", ".Strip.Item1"], ["Badge", "badge.png", ".Near.Badge"]]) {
		const picked = crop(query, file);
		assert.equal(picked.status, 0, picked.stderr);
		assert.ok(picked.stdout.split("\n")[0].endsWith(expected), picked.stdout);
		const png = PNG.sync.read(fs.readFileSync(path.join(dir, file)));
		assert.ok(png.width > 0 && png.height > 0);
	}
	const outside = crop("Item14", "item14.png");
	assert.equal(outside.status, 1, outside.stderr);
	assert.match(outside.stderr, /^CoreGui\.RInterfaceStory\.StoryTarget\.Strip\.Item14 is outside the image: rect \[520, 0, 40, 40\], image 400x200 \(logical px; render\.png \d+x\d+\)\n$/);
	assert.equal(fs.existsSync(path.join(dir, "item14.png")), false);
	// Without --out the crop is crop-<name>.png beside render.png, named so every OS keeps it as one file of that name
	// (a colon made Windows write the PNG to an alternate stream of "crop-H", a slash a missing folder)
	for (const [query, file] of [["Row:1", "crop-Row_1 (Two) _a_b_c_d_e_f_.png"], ["H:One", "crop-H_One.png"]]) {
		const picked = spawnSync(process.execPath, ["cli/inspect.mjs", "crop", out, query, "--zoom", "1"], { cwd: root, encoding: "utf8", windowsHide: true });
		assert.equal(picked.status, 0, picked.stderr);
		assert.ok(picked.stdout.trimEnd().endsWith(`crop → ${path.join(out, file)}`), picked.stdout);
		assert.ok(fs.readdirSync(out).includes(file), `${file} in ${fs.readdirSync(out).join(", ")}`);
		assert.ok(PNG.sync.read(fs.readFileSync(path.join(out, file))).width > 0);
	}
	assert.deepEqual(fs.readdirSync(out).filter(name => name.startsWith("crop-")).sort(), ["crop-H_One.png", "crop-Row_1 (Two) _a_b_c_d_e_f_.png"]);
	fs.rmSync(dir, { recursive: true, force: true });
	console.log("CLI inspect crop: PASS (named node before substring matches, inside the image before outside, outside is an error, a default name every OS keeps)");
}

// inspect diff: a pixel that only its alpha tells apart (black, transparent) differs
{
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-inspect-diff-"));
	const render = (name, alpha) => {
		const png = new PNG({ width: 2, height: 1 });
		png.data.set([0, 0, 0, alpha, 0, 0, 0, 0]);
		fs.mkdirSync(path.join(dir, name));
		fs.writeFileSync(path.join(dir, name, "render.png"), PNG.sync.write(png));
		fs.writeFileSync(path.join(dir, name, "scene.json"), JSON.stringify({ viewport: { width: 2, height: 1, scale: 1 }, nodes: [{ id: 1, name: "Gui", path: "Gui", class: "ScreenGui", rect: [0, 0, 2, 1] }] }));
		return path.join(dir, name);
	};
	const result = spawnSync(process.execPath, ["cli/inspect.mjs", "diff", render("a", 255), render("b", 0)], { cwd: root, encoding: "utf8", windowsHide: true });
	assert.equal(result.status, 0, result.stderr);
	assert.match(result.stdout, /pixels: 1 of 2 differ/);
	fs.rmSync(dir, { recursive: true, force: true });
	console.log("CLI inspect diff: PASS (a pixel that only its alpha tells apart differs)");
}

// --actions: a bad list is a usage error before anything runs (exit 64, no output directory);
// click / drag by node path (located when the action runs), and a path that matches nothing fails
// the render by name. --isolated / R_INTERFACE_ISOLATED: the render service client neither starts nor contacts one.
{
	const { readActions, UsageError } = await import("../../cli/actions.mjs");
	const bad = (spec, pattern, options) => assert.throws(() => readActions(spec, options), error => error instanceof UsageError && pattern.test(error.message), spec);
	bad('[{"t":0.1,"type":"move","x":250,"y":250', /^--actions: not valid JSON: /);
	bad('{"type":"move","x":1,"y":1}', /^--actions: a JSON list of actions expected, not an object$/);
	bad('[{"type":"move","x":1,"y":1},{"type":"clik"}]', /^--actions\[1\] \(clik\): unknown type "clik" \(one of move, /);
	bad('[{"type":"move","x":"1","y":2}]', /^--actions\[0\] \(move\): `x` must be a number, not a string$/);
	bad('[{"type":"key"}]', /^--actions\[0\] \(key\): `key` \(a string\) is missing$/);
	bad('[{"type":"click"}]', /^--actions\[0\] \(click\): click: needs `node` \(or `target`\) or x, y$/);
	bad('[{"type":"click","node":"A","x":1,"y":1}]', /give a node or x, y, not both/);
	bad('[{"type":"click","node":"A","anchor":{"x":"0"}}]', /^--actions\[0\] \(click\): click: `anchor`: `x` must be a number/);
	bad('[{"type":"drag","from":"A"}]', /^--actions\[0\] \(drag\): drag: needs `to`/);
	bad('[{"type":"wheel","node":"A","x":1,"y":1,"notches":1}]', /^--actions\[0\] \(wheel\): wheel: give a node or x, y, not both/);
	bad('[{"type":"wheel","x":1,"y":1,"offset":{"x":1},"notches":1}]', /^--actions\[0\] \(wheel\): wheel: `offset` needs a `node`$/);
	bad('[{"type":"wheel","target":5,"notches":1}]', /^--actions\[0\] \(wheel\): wheel: `target` must be a node path string, not a number$/);
	bad('[{"type":"wheel","node":"A"}]', /^--actions\[0\] \(wheel\): wheel: needs `notches`/);
	bad('[{"type":"stick","x":1}]', /^--actions\[0\] \(stick\): stick: needs `y` \(from -1 to 1\)$/);
	bad('[{"type":"stick","x":-1.5,"y":0}]', /^--actions\[0\] \(stick\): `x` must be from -1 to 1, not -1\.5$/);
	bad('[{"type":"stick","x":0,"y":0,"stick":3}]', /^--actions\[0\] \(stick\): `stick` must be 1 or 2, not 3$/);
	assert.equal(readActions('[{"t":0.1,"type":"stick","x":0.8,"y":-0.6},{"t":0.2,"type":"stick","x":0,"y":0},{"type":"stick","x":1,"y":0,"stick":2}]').length, 3);
	// (actions after a render's --time are no error: they have not happened by the capture)
	assert.equal(readActions('[{"t":0.9,"type":"drag","from":"A","to":"B"},{"t":10,"type":"click","node":"A"}]').length, 2);
	bad(path.join(os.tmpdir(), "r-interface-no-such-actions.json"), /no such file/);
	assert.deepEqual(readActions('[{"t":0.2,"type":"click","target":"Toggle","anchor":{"x":0.1},"offset":{"x":1,"y":0},"button":1,"hold":0.05},{"t":0.3,"type":"drag","node":"A","to":{"x":1,"y":2},"steps":3,"duration":0.1},{"frame":2,"type":"wheel","dy":100},{"type":"wheel","node":"Panel","anchor":{"y":0.2},"offset":{"x":-4},"notches":-1}]').length, 4);

	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-cli-actions-"));
	fs.writeFileSync(path.join(dir, "toggle.luau"), `return function(Target)
	local Panel = Instance.new("Frame")
	Panel.Name = "Panel"
	Panel.Position = UDim2.fromOffset(20, 20)
	Panel.Size = UDim2.fromOffset(300, 120)
	Panel.Parent = Target
	local Toggle = Instance.new("TextButton")
	Toggle.Name = "Toggle"
	Toggle.Text = "Off"
	Toggle.Size = UDim2.fromOffset(120, 40)
	Toggle.Parent = Panel
	Toggle.Activated:Connect(function()
		Toggle.Text = if Toggle.Text == "Off" then "On" else "Off"
		-- The layout shifts after each click: the next click must still find the button
		Toggle.Position += UDim2.fromOffset(60, 30)
	end)
end
`);
	const render = (out, actions, extra = []) => spawnSync(process.execPath, ["cli/r-interface.mjs", "render", "--fixture", path.join(dir, "toggle.luau"), "--viewport", "400x200", "--no-png", "--offline", "--json",
		"--out", path.join(dir, out), "--actions", actions, ...extra], { cwd: root, encoding: "utf8", windowsHide: true, env: { ...process.env, R_INTERFACE_STATE_DIR: path.join(dir, "state"), R_INTERFACE_NO_SERVICE: "1" } });

	const refused = render("bad", '[{"t":0.1,"type":"move","x":250,"y":250');
	assert.equal(refused.status, 64, refused.stderr);
	assert.equal(refused.stdout, "");
	assert.match(refused.stderr, /^r-interface: --actions: not valid JSON: /);
	assert.equal(fs.existsSync(path.join(dir, "bad")), false);
	const unknown = render("bad", '[{"type":"click","node":"Panel.Toggle"},{"type":"tap","x":1,"y":2}]');
	assert.equal(unknown.status, 64, unknown.stderr);
	assert.match(unknown.stderr, /^r-interface: --actions\[1\] \(tap\): unknown type "tap"/);
	assert.equal(fs.existsSync(path.join(dir, "bad")), false);

	const text = out => JSON.parse(fs.readFileSync(path.join(dir, out, "scene.json"), "utf8")).nodes.find(node => node.name === "Toggle")?.props?.text;
	// Three clicks, the second by a suffix path and an anchor, the third by coordinates on the moved button
	const clicked = render("clicked", JSON.stringify([
		{ t: 0.2, type: "click", node: "Panel.Toggle" },
		{ t: 0.4, type: "click", target: "StoryTarget.Panel.Toggle", anchor: { x: 0.1, y: 0.5 }, hold: 0.05 },
		{ t: 0.6, type: "click", x: 20 + 120 + 60, y: 20 + 60 + 20 },
	]));
	assert.equal(clicked.status, 0, clicked.stderr);
	assert.equal(JSON.parse(clicked.stdout).status, "ok");
	assert.equal(text("clicked"), "On");

	const missing = render("missing", '[{"t":0.2,"type":"click","node":"Panel.Toggle"},{"t":0.3,"type":"click","node":"Panel.Missing"}]');
	assert.equal(missing.status, 2, missing.stderr);
	const summary = JSON.parse(missing.stdout);
	assert.equal(summary.status, "error");
	assert.match(summary.failure, /--actions\[1\] \(click at t=0\.3\): no GUI node matches "Panel\.Missing"/);
	assert.match(summary.failure, /nodes\[\]\.path.*scene\.json/);
	const scene = JSON.parse(fs.readFileSync(path.join(dir, "missing", "scene.json"), "utf8"));
	assert.ok(scene.nodes.some(node => node.path?.endsWith(".Panel.Toggle")));
	assert.doesNotMatch(summary.failure, /--tree|cli\/inspect\.mjs|"cmd":"scene"/);
	assert.equal(text("missing"), "On", "the rest of the timeline ran");

	// The service client with --isolated / R_INTERFACE_NO_SERVICE: nothing started or contacted; render() runs in a
	// process of its own (here: fails on the missing fixture), stories() and status() answer null
	for (const env of [{ R_INTERFACE_ISOLATED: "1" }, { R_INTERFACE_NO_SERVICE: "1" }]) {
		const client = spawnSync(process.execPath, ["--input-type=module", "-e", `
import http from 'node:http';
const { render, stories, status } = await import('./cli/client.mjs');
http.request = () => { throw new Error('contacted a service'); };
const results = [await render({ fixture: 'x.luau' }), await stories('.'), await status()];
if (!results[0].error || /contacted a service/.test(results[0].error) || results[1] !== null || results[2] !== null) throw new Error(JSON.stringify(results));
`], { cwd: root, encoding: "utf8", windowsHide: true, env: { ...process.env, R_INTERFACE_ISOLATED: "", R_INTERFACE_NO_SERVICE: "", ...env } });
		assert.equal(client.status, 0, client.stderr);
	}
	fs.rmSync(dir, { recursive: true, force: true });
	console.log("CLI actions: PASS (validation exits 64 before any output, click by path / suffix / anchor / coordinates after layout shifts, unknown path fails the render, --isolated service client)");
}

// A profiled render (--profile) runs in a process of its own, never through the render service, writes the
// engine's profile to <out>/profile and names it in the summary
{
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-cli-profile-"));
	fs.writeFileSync(path.join(dir, "label.luau"), `return function(Target)
	local Label = Instance.new("TextLabel")
	Label.Size = UDim2.fromOffset(200, 40)
	Label.Text = "Profiled"
	Label.Parent = Target
end
`);
	const args = { fixture: path.join(dir, "label.luau"), viewport: "400x200", "no-png": true, offline: true, out: path.join(dir, "out"), profile: "work,heap,caches" };
	const result = spawnSync(process.execPath, ["--input-type=module", "-e", `
import http from 'node:http';
let contacted = false;
http.request = () => { contacted = true; throw new Error('contacted a service'); };
const { render } = await import('./cli/r-interface.mjs');
const summary = await render(${JSON.stringify(args)}, { service: true });
console.log(JSON.stringify({ summary, contacted }));
`], { cwd: root, encoding: "utf8", windowsHide: true, env: { ...process.env, R_INTERFACE_STATE_DIR: path.join(dir, "state"), R_INTERFACE_ISOLATED: "", R_INTERFACE_NO_SERVICE: "" } });
	assert.equal(result.status, 0, result.stderr);
	const { summary, contacted } = JSON.parse(result.stdout.trim().split(/\r?\n/).pop());
	// (the service client falls back to a render of its own when a request fails: what counts is that none was made)
	assert.equal(contacted, false, "a profiled render never contacts the render service");
	assert.equal(summary.status, "ok");
	assert.equal(path.resolve(summary.profile), path.resolve(dir, "out", "profile"));
	const profile = JSON.parse(fs.readFileSync(path.join(summary.profile, "profile.json"), "utf8"));
	assert.equal(profile.run.command, "render");
	// (the mount is startup's, the run after it frames')
	assert.deepEqual(profile.phases, ["startup", "frames"]);
	assert.ok(profile.work.script_insns > 0, JSON.stringify(profile.work));
	assert.ok(profile.emulator.caches.some(cache => cache.name === "layout records" && cache.hits + cache.misses > 0), JSON.stringify(profile.emulator));
	assert.match(result.stderr, /heap at end: .* reachable in /);
	// the profile viewer reads it: the Caches view as text lists the layout's caches; every view as a PNG
	const viewer = spawnSync(process.execPath, [path.join("cli", "r-interface.mjs"), "profile", "render", summary.profile, "--view", "caches", "--out", "-"], { cwd: root, encoding: "utf8", windowsHide: true, env: { ...process.env, R_INTERFACE_STATE_DIR: path.join(dir, "state") } });
	assert.equal(viewer.status, 0, viewer.stderr);
	assert.match(viewer.stdout, /r-engine's caches/);
	assert.match(viewer.stdout, /layout records/);
	const shots = path.join(dir, "views");
	const all = spawnSync(process.execPath, [path.join("cli", "r-interface.mjs"), "profile", "render", summary.profile, "--view", "all", "--out", shots, "--size", "100x30"], { cwd: root, encoding: "utf8", windowsHide: true, env: { ...process.env, R_INTERFACE_STATE_DIR: path.join(dir, "state") } });
	assert.equal(all.status, 0, all.stderr);
	for (const view of ["overview", "flame", "calls", "source", "heap", "caches", "issues"]) {
		assert.ok(fs.existsSync(path.join(shots, `${view}.png`)), `${view}.png`);
	}
	assert.match(all.stdout, /!\[Overview\]\(/);
	fs.rmSync(dir, { recursive: true, force: true });
	console.log("CLI profile: PASS (render --profile runs without the render service, writes <out>/profile with the layout's caches, names it in the summary; profile render draws its views)");
}

// An entry script started through a linked folder runs: Node names the module by its real path and the
// command line's entry as written, and compared as text the two looked like different files, so the
// script ran nothing and exited 0
{
	const dir = fs.mkdtempSync(path.join(root, "out", "cli-linked-"));
	const link = path.join(dir, "linked");
	fs.symlinkSync(path.resolve(root), link, "junction");
	const env = { ...process.env, R_INTERFACE_STATE_DIR: path.join(dir, "state") };
	try {
		const usage = spawnSync(process.execPath, [path.join(link, "cli", "r-interface.mjs")], { cwd: dir, encoding: "utf8", windowsHide: true, env });
		assert.equal(usage.status, 0, usage.stderr);
		assert.match(usage.stdout, /r-interface render --story/);
		const unknown = spawnSync(process.execPath, [path.join(link, "cli", "r-interface.mjs"), "no-such-command"], { cwd: dir, encoding: "utf8", windowsHide: true, env });
		assert.equal(unknown.status, 1, "an unknown command fails through a link too");
		const inspect = spawnSync(process.execPath, [path.join(link, "cli", "inspect.mjs"), "tree", path.join(dir, "no-such-render")], { cwd: dir, encoding: "utf8", windowsHide: true, env });
		assert.notEqual(inspect.status, 0, "inspect reports a missing render through a link too");
		// --state-dir is an option of the entry scripts under the checkout, which the link's path still names
		const stated = spawnSync(process.execPath, [path.join(link, "cli", "r-interface.mjs"), "--state-dir", path.join(dir, "other-state")], { cwd: dir, encoding: "utf8", windowsHide: true, env });
		assert.equal(stated.status, 0, stated.stderr);
		assert.match(stated.stdout, /r-interface render --story/);
	} finally {
		fs.rmSync(dir, { recursive: true, force: true });
	}
	console.log("CLI through a linked folder: PASS (r-interface and inspect run when started by a symlinked path, and take --state-dir)");
}

// Doctor uses the native problem flags even when the words look like a warning (or don't).
{
	const strings = { studio: "missing", viewports: "worker" };
	const reply = checks => ({ status: 0, stdout: JSON.stringify(checks) });
	const calls = [];
	const clean = nativeDoctor([], false, args => {
		calls.push(args);
		return reply({ ...strings, problems: [] });
	});
	assert.deepEqual(calls, [["doctor", "--json"]]);
	assert.deepEqual(clean, { studioInstall: strings.studio, viewports: strings.viewports, problems: [] });
	const failed = nativeDoctor([], true, args => {
		assert.deepEqual(args, ["doctor", "--json", "--gpu"]);
		return reply({ ...strings, gpu: "no adapter", problems: ["studio", "viewports", "gpu"] });
	});
	assert.deepEqual(failed.problems, ["studioInstall", "viewports", "gpu"]);
	assert.equal(failed.gpu, "no adapter");
	const software = nativeDoctor([], true, () => reply({ ...strings, gpu: "software fallback", problems: [] }));
	assert.deepEqual(software.problems, []);
	assert.equal(software.gpu, "software fallback");
	const old = nativeDoctor([], true, args => args.includes("--gpu") ? { status: 2 } : reply(strings));
	assert.equal(old.studioInstall, strings.studio);
	assert.equal(old.viewports, strings.viewports);
	assert.deepEqual(old.problems, ["gpu"]);
	assert.match(old.gpu, /not checked/);
	console.log("CLI doctor: PASS (native problems, optional adapter and older engines)");
}

// R_INTERFACE_BIN naming a missing file (or a directory) is an error naming the path and what to do,
// never a fallback into a cold build.
{
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-cli-missing-engine-"));
	const missingPath = path.join(dir, "no-such-r-interface.exe");
	const stateDir = path.join(dir, "state");
	const env = { ...process.env, R_INTERFACE_BIN: missingPath, R_INTERFACE_STATE_DIR: stateDir, R_INTERFACE_NO_SERVICE: "1" };
	try {
		// Direct findEngine() / ensureEngine() check
		const checkMod = spawnSync(process.execPath, ["--input-type=module", "-e", `
import assert from "node:assert/strict";
import { findEngine, ensureEngine } from "./cli/engine.mjs";
assert.throws(() => findEngine(), err => err.message.includes(${JSON.stringify(missingPath)}) && /unset R_INTERFACE_BIN/i.test(err.message));
await assert.rejects(() => ensureEngine(), err => err.message.includes(${JSON.stringify(missingPath)}) && /unset R_INTERFACE_BIN/i.test(err.message));
`], { cwd: root, encoding: "utf8", windowsHide: true, env });
		assert.equal(checkMod.status, 0, checkMod.stderr);

		// A directory path is also refused as not a file
		const checkDir = spawnSync(process.execPath, ["--input-type=module", "-e", `
import assert from "node:assert/strict";
import { findEngine } from "./cli/engine.mjs";
assert.throws(() => findEngine(), err => err.message.includes(${JSON.stringify(dir)}) && /not a file/i.test(err.message));
`], { cwd: root, encoding: "utf8", windowsHide: true, env: { ...env, R_INTERFACE_BIN: dir } });
		assert.equal(checkDir.status, 0, checkDir.stderr);

		// End-to-end CLI invocation refuses and never starts a build into R_INTERFACE_STATE_DIR
		const cliRes = spawnSync(process.execPath, ["cli/r-interface.mjs", "diff", "--help"], { cwd: root, encoding: "utf8", windowsHide: true, env });
		assert.notEqual(cliRes.status, 0, "r-interface with missing R_INTERFACE_BIN must exit non-zero");
		assert.ok(cliRes.stderr.includes(missingPath), `expected missing path in stderr, got: ${cliRes.stderr}`);
		assert.match(cliRes.stderr, /unset R_INTERFACE_BIN/i);
		assert.equal(fs.existsSync(path.join(stateDir, "native-app")), false, "missing R_INTERFACE_BIN must never trigger a native-app build");

		// `r-interface doctor` still runs and reports the missing R_INTERFACE_BIN
		const docRes = spawnSync(process.execPath, ["cli/r-interface.mjs", "doctor"], { cwd: root, encoding: "utf8", windowsHide: true, env });
		assert.equal(docRes.status, 0, docRes.stderr);
		const doc = JSON.parse(docRes.stdout);
		assert.ok(doc.problems.includes("engine"));
		assert.equal("gpu" in doc, false);
		assert.ok(doc.engine.includes(missingPath) && doc.engine.includes("missing"), doc.engine);
	} finally {
		fs.rmSync(dir, { recursive: true, force: true });
	}
	console.log("CLI missing R_INTERFACE_BIN: PASS (errors with path and remedy, never starts a cold build)");
}

// `r-interface cost` is removed: it says so, and `sequence --cost` is refused
{
	for (const [args, message] of [[["cost", "--story", "x.story.luau"], /cost was removed/], [["sequence", "--story", "x.story.luau", "--cost"], /--cost was removed/]]) {
		const gone = spawnSync(process.execPath, ["cli/r-interface.mjs", ...args], { cwd: root, encoding: "utf8", windowsHide: true });
		assert.equal(gone.status, 64, gone.stderr);
		assert.match(gone.stderr, message);
	}
	console.log("CLI cost: PASS (removed, with a message)");
}

// Golden suite: R_INTERFACE_STATE_DIR is preserved into engine/batch runs so cloud fonts fetched into an
// isolated state dir are read by the engine and normalized to match golden.json, and skipped runs
// are stated explicitly in the summary.
{
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-golden-state-"));
	const stateDir = path.join(dir, "state");
	const env = { ...process.env, R_INTERFACE_STATE_DIR: stateDir, R_INTERFACE_NO_SERVICE: "1" };
	try {
		const first = spawnSync(process.execPath, ["tools/engine/golden.mjs", "--fast", "--filter", "fast/edit/text-probe-rich", "--rerun"], {
			cwd: root, encoding: "utf8", windowsHide: true, env,
		});
		assert.equal(first.status, 0, `golden in isolated R_INTERFACE_STATE_DIR failed:\n${first.stdout}\n${first.stderr}`);
		assert.match(first.stdout, /\b(\d+)\/\1 identical to the golden output/, first.stdout);
		assert.doesNotMatch(first.stdout, /could not get cloud font inputs/, first.stdout);
		// (the frozen inputs golden reads: R_INTERFACE_GOLDEN_INPUTS's, as golden.mjs --inputs, else the checkout's)
		const inputs = process.env.R_INTERFACE_GOLDEN_INPUTS ? path.resolve(process.env.R_INTERFACE_GOLDEN_INPUTS) : path.join(root, "out", "golden");
		const hasFrozenFonts = fs.existsSync(path.join(inputs, "fonts"));
		if (!hasFrozenFonts) {
			assert.ok(fs.existsSync(path.join(stateDir, "assets")), "cloud fonts must be cached inside R_INTERFACE_STATE_DIR/assets");
		}

		const second = spawnSync(process.execPath, ["tools/engine/golden.mjs", "--fast", "--filter", "fast/edit/text-probe-rich"], {
			cwd: root, encoding: "utf8", windowsHide: true, env,
		});
		assert.equal(second.status, 0, `golden cached rerun failed:\n${second.stdout}\n${second.stderr}`);
		assert.match(second.stdout, /skipped as unchanged/, second.stdout);
	} finally {
		fs.rmSync(dir, { recursive: true, force: true });
	}
	console.log("Golden isolated state: PASS (R_INTERFACE_STATE_DIR cloud fonts pass and skips are reported)");
}

// `r-interface sequence --cursor`: draws the platform pointer at scripted positions (scaled by device scale)
// with hover/click/text states, re-composites cleanly over unchanged UI frames without ghosting,
// aligns with `--crop`, and stays off by default.
{
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-seq-cursor-"));
	const env = { ...process.env, R_INTERFACE_STATE_DIR: path.join(dir, "state"), R_INTERFACE_NO_SERVICE: "1" };
	const runSeq = (outDir, extra = []) => spawnSync(process.execPath, [
		"cli/r-interface.mjs", "sequence", "--fixture", path.join(dir, "cursor-story.luau"),
		"--viewport", "400x240", "--scale", "1.5", "--no-snapshots", "--no-video", "--offline", "--json",
		"--from", "0", "--frames", "8", "--fps", "10", "--actions", actions, "--out", outDir, ...extra,
	], { cwd: root, encoding: "utf8", windowsHide: true, env });
	const actions = JSON.stringify([
		{ t: 0.08, type: "move", x: 40, y: 40 },
		{ t: 0.18, type: "move", x: 40, y: 160 },
		{ t: 0.28, type: "move", x: 150, y: 90 },
		{ t: 0.38, type: "click", x: 150, y: 90 },
		{ t: 0.58, type: "move", x: 290, y: 90 },
		{ t: 0.68, type: "leave" },
	]);
	try {
		fs.writeFileSync(path.join(dir, "cursor-story.luau"), [
			"return function(Target)",
			"	local Bg = Instance.new(\"Frame\")",
			"	Bg.Size = UDim2.fromScale(1, 1)",
			"	Bg.BackgroundColor3 = Color3.fromRGB(24, 28, 36)",
			"	Bg.BorderSizePixel = 0",
			"	Bg.Parent = Target",
			"	local Btn = Instance.new(\"TextButton\")",
			"	Btn.Name = \"Btn\"",
			"	Btn.Position = UDim2.fromOffset(100, 60)",
			"	Btn.Size = UDim2.fromOffset(100, 60)",
			"	Btn.BackgroundColor3 = Color3.fromRGB(40, 80, 140)",
			"	Btn.AutoButtonColor = false",
			"	Btn.Text = \"\"",
			"	Btn.Parent = Target",
			"	local Box = Instance.new(\"TextBox\")",
			"	Box.Name = \"Box\"",
			"	Box.Position = UDim2.fromOffset(240, 60)",
			"	Box.Size = UDim2.fromOffset(100, 60)",
			"	Box.BackgroundColor3 = Color3.fromRGB(40, 110, 70)",
			"	Box.Text = \"\"",
			"	Box.Parent = Target",
			"end",
			"",
		].join("\n"));

		const offDir = path.join(dir, "off");
		const onDir = path.join(dir, "on");
		const cropDir = path.join(dir, "crop");
		for (const [label, res] of [
			["off", runSeq(offDir)],
			["on", runSeq(onDir, ["--cursor"])],
			["crop", runSeq(cropDir, ["--cursor", "--crop", "80,40,140,100"])],
		]) {
			assert.equal(res.status, 0, `sequence ${label} failed:\n${res.stdout}\n${res.stderr}`);
		}

		const readPng = (base, index) => PNG.sync.read(fs.readFileSync(path.join(base, "frames", `${String(index).padStart(5, "0")}.png`)));
		const diffIn = (a, b, w, [rx, ry, rw, rh]) => {
			let n = 0;
			for (let y = ry; y < ry + rh; y++) {
				for (let x = rx; x < rx + rw; x++) {
					const o = (y * w + x) * 4;
					if (a[o] !== b[o] || a[o + 1] !== b[o + 1] || a[o + 2] !== b[o + 2] || a[o + 3] !== b[o + 3]) n++;
				}
			}
			return n;
		};

		const off0 = readPng(offDir, 0), off1 = readPng(offDir, 1), off3 = readPng(offDir, 3), off7 = readPng(offDir, 7);
		assert.equal(off0.width, 600);
		assert.equal(off0.height, 360);
		assert.ok(off0.data.equals(off1.data), "cursor must stay off by default");
		assert.ok(off0.data.equals(off3.data), "hover without --cursor must not paint cursor pixels");

		const on = Array.from({ length: 8 }, (_, i) => readPng(onDir, i));
		assert.ok(on[0].data.equals(off0.data), "no cursor before first pointer action");
		assert.ok(on[7].data.equals(off7.data), "no cursor after pointer leaves");
		assert.ok(diffIn(on[1].data, off1.data, 600, [20, 20, 90, 90]) > 80, "idle cursor drawn at (40,40)*1.5");
		assert.equal(diffIn(on[1].data, off1.data, 600, [20, 200, 90, 90]), 0, "no stray pixels at future position");
		assert.equal(diffIn(on[2].data, off1.data, 600, [20, 20, 90, 90]), 0, "old cursor must not ghost");
		assert.ok(diffIn(on[2].data, off1.data, 600, [20, 200, 90, 90]) > 80, "cursor moved to (40,160)*1.5");
		assert.ok(diffIn(on[3].data, off3.data, 600, [175, 85, 100, 100]) > 80, "hover cursor drawn over Btn");
		assert.ok(diffIn(on[4].data, off3.data, 600, [175, 85, 100, 100]) > 60, "click cursor drawn over Btn");
		assert.ok(diffIn(on[3].data, on[4].data, 600, [175, 85, 100, 100]) > 20, "click cursor must differ from hover cursor");
		assert.ok(on[5].data.equals(on[3].data), "unchanged quiet frame after click must cleanly revert to hover pixels");
		assert.ok(diffIn(on[6].data, off3.data, 600, [395, 85, 80, 100]) > 30, "I-beam cursor drawn over TextBox");

		const crop3 = readPng(cropDir, 3);
		assert.equal(crop3.width, 210);
		assert.equal(crop3.height, 150);
		for (let y = 0; y < crop3.height; y++) {
			const srcStart = ((y + 60) * 600 + 120) * 4;
			const dstStart = y * crop3.width * 4;
			assert.ok(
				crop3.data.subarray(dstStart, dstStart + crop3.width * 4).equals(on[3].data.subarray(srcStart, srcStart + crop3.width * 4)),
				`cropped --cursor row ${y} must match uncropped slice`,
			);
		}
	} finally {
		fs.rmSync(dir, { recursive: true, force: true });
	}
	console.log("CLI sequence --cursor: PASS (off by default, move/hover/click/text/leave, unchanged frames, and --crop)");
}
