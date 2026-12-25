// `r-interface compare` mounts every kind of story in Studio as the storybook mounts it. The script it sends to Studio
// (cli/compare.mjs MOUNT_LUAU) runs here in the engine, as a fixture: each story must give the GUI that a render of the
// story gives, be taken down by the unmount it leaves in _G, and a module that returns no story must fail.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import { compareLayout, MOUNT_LUAU, storyInstancePath } from "../../cli/compare.mjs";
import { engineBaseArgs, ensureEngine } from "../../cli/engine.mjs";
import { storybookPaths } from "../../cli/rojo.mjs";

const examples = fileURLToPath(new URL("../../examples/project/src", import.meta.url));
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-compare-stories-"));
const root = path.join(dir, "src");
const write = (file, text) => {
	fs.mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
	fs.writeFileSync(path.join(root, file), text);
};

// Stand-ins for the UI libraries, enough to show which renderer mounted a story and to take it down again
write("ReplicatedStorage/Fake.luau", `local Fake = {}
function Fake.createElement(Type, Props)
	return { ["$$typeof"] = "element", type = Type, component = Type, props = Props or {} }
end
local function Build(Element, Container)
	if type(Element.type) == "function" then
		return Build(Element.type(Element.props), Container)
	end
	local Made = Instance.new(Element.type)
	for Key, Value in Element.props do
		Made[Key] = Value
	end
	Made.Parent = Container
	return Made
end
function Fake.createRoot(Container)
	local Root = {}
	function Root:render(Element)
		Build(Element, Container)
	end
	function Root:unmount()
		Container:ClearAllChildren()
	end
	return Root
end
Fake.React = { createElement = Fake.createElement }
Fake.ReactRoblox = { createRoot = Fake.createRoot }
Fake.Roact = { createElement = Fake.createElement, mount = Build, unmount = function(Tree) Tree:Destroy() end }
function Fake.Value(Current)
	return { get = function() return Current end }
end
function Fake.source(Current)
	return function() return Current end
end
function Fake.mount(Component, Target)
	local Made = Component()
	Made.Parent = Target
	return function() Made:Destroy() end
end
return Fake
`);
const fake = "local Fake = require(game:GetService(\"ReplicatedStorage\").Fake)\n";
const label = text => `local Label = Instance.new("TextLabel")\n\t\tLabel.Size = UDim2.fromOffset(120, 30)\n\t\tLabel.Text = ${text}`;
const element = "Fake.createElement(\"TextLabel\", { Text = props.controls.text, Size = UDim2.fromOffset(90, 30) })";
const table = (keys, story) => `${fake}return {\n\t${keys}controls = { text = "Hi" },\n\tstory = ${story},\n}\n`;
const stories = {
	"Hoarcekat.story.luau": `return function(Target)\n\t\t${label("\"Hoarcekat\"")}\n\t\tLabel.Parent = Target\n\treturn function() Label:Destroy() end\nend\n`,
	"Vide.story.luau": table("vide = Fake, ", `function(props)\n\t\t${label("props.controls.text()")}\n\t\treturn Label\n\tend`),
	"UiLabsReact.story.luau": table("react = Fake.React, reactRoblox = Fake.ReactRoblox, ", `function(props) return ${element} end`),
	"React.story.luau": table("packages = { React = Fake.React, ReactRoblox = Fake.ReactRoblox }, ", `function(props) return ${element} end`),
	"Roact.story.luau": table("packages = { Roact = Fake.Roact }, ", `function(props) return ${element} end`),
	"Fusion.story.luau": table("packages = { Fusion = Fake }, ", `function(props)\n\t\t${label("props.controls.text:get()")}\n\t\treturn Label\n\tend`),
	"FlipbookVide.story.luau": table("packages = { Vide = Fake }, ", `function(props)\n\t\t${label("props.controls.text()")}\n\t\treturn Label\n\tend`),
	"Manual.story.luau": table("packages = {}, ", `function(container, props)\n\t\t${label("props.controls.text")}\n\t\tLabel.Parent = container\n\tend`),
	"Instance.story.luau": `${label("\"Instance\"")}\nreturn { story = Label }\n`,
	// (their storybook gives them React, and wraps each story in a frame)
	"Kit/Element.story.luau": `${fake}return { story = Fake.createElement("TextLabel", { Text = "Element", Size = UDim2.fromOffset(60, 30) }) }\n`,
	"Kit/Mapped.story.luau": table("", `function(props) return ${element} end`),
	"Kit/Group.story.luau": `${fake}return { stories = {\n\tFirst = function() return Fake.createElement("Frame", { Name = "First" }) end,\n\tSecond = function() return Fake.createElement("Frame", { Name = "Second" }) end,\n} }\n`,
};
for (const [file, source] of Object.entries(stories)) write(`ReplicatedStorage/Stories/${file}`, source);
write("ReplicatedStorage/Stories/NoStory.story.luau", "return { controls = {} }\n");
write("ReplicatedStorage/Kit.storybook.luau", `${fake}return {
	storyRoots = { script.Parent.Stories.Kit },
	packages = { React = Fake.React, ReactRoblox = Fake.ReactRoblox },
	mapStory = function(Story)
		return function(props)
			local Around = Instance.new("Frame")
			Around.Name = "MappedByTheStorybook"
			Around.Parent = props.container
			return if type(Story) == "function" then Story(props) else Story
		end
	end,
}
`);

const cases = [
	...Object.keys(stories).map(file => ({ file })),
	{ file: "React.story.luau", controls: { text: "Set" } },
	{ file: "Kit/Group.story.luau", entry: "Second" },
	{ root: examples, file: "Badge.story.luau" },
	{ root: examples, file: "Badge.story.luau", controls: { "Label": "Sale", "Style.Wide": true } },
	{ root: examples, file: "Button.story.luau" },
	{ root: examples, file: "Button.story.luau", controls: { Wide: true } },
	// (a function that returns no cleanup)
	{ root: examples, file: "Card.story.luau", keeps: true },
	{ root: examples, file: "Label.story.luau" },
	{ root: examples, file: "Label.story.luau", entry: "Wide", controls: { "Style.Source": "ReplicatedStorage", "Size": 2, "Ink": [1, 0.9, 0.5] } },
];

try {
	const engine = process.env.R_INTERFACE_BIN || await ensureEngine();
	const run = async (name, roots, ...args) => {
		const out = path.join(dir, `${name}.json`);
		const { status, stderr } = await new Promise((resolve, reject) => {
			const child = spawn(engine, [...engineBaseArgs(), "--roots", roots, "--viewport", "800x400", "--scale", "1", "--no-snapshots", ...args, "--out", out], { windowsHide: true, stdio: ["ignore", "ignore", "pipe"] });
			let stderr = "";
			child.stderr.on("data", chunk => { stderr += chunk; });
			child.on("error", reject);
			child.on("close", status => resolve({ status, stderr }));
		});
		assert.equal(status, 0, stderr);
		return JSON.parse(fs.readFileSync(out, "utf8"));
	};
	// The mount script's answer, and what its unmount leaves of the story. A fixture has no loadstring, by which the script
	// loads a module's current source: here that is the module itself.
	const mount = async (name, roots, story, options) => {
		const script = MOUNT_LUAU({ pathParts: storyInstancePath(story, { roots: [roots] }), width: 800, height: 400, background: [46, 46, 46], time: 0.2, storybooks: storybookPaths({ roots: [roots] }), ...options });
		const fixture = path.join(dir, `${name}.luau`);
		fs.writeFileSync(fixture, `return function()
	local RealRequire = require
	local function loadstring(Source)
		for _, Module in game:GetDescendants() do
			if Module:IsA("ModuleScript") and Module.Source == Source then
				return function()
					return RealRequire(Module)
				end
			end
		end
		return nil, "no module has this source"
	end
	local Answer = (function()
${script}
	end)()
	print("ANSWER " .. Answer)
	if type(_G.__R_INTERFACE_UNMOUNT) == "function" then
		_G.__R_INTERFACE_UNMOUNT()
		print("LEFT " .. #game:GetService("CoreGui").__R_INTERFACE_Compare.StoryTarget:GetChildren())
	end
end
`);
		const scene = await run(`${name}-mount`, roots, "--fixture", fixture, "--time", "2");
		const said = prefix => (scene.diagnostics.output || []).map(entry => String(entry.message)).find(message => message.startsWith(prefix))?.slice(prefix.length);
		assert.ok(said("ANSWER "), `${name}: the mount script did not answer: ${scene.failure}`);
		return { answer: JSON.parse(said("ANSWER ")), left: said("LEFT ") };
	};
	let index = 0;
	for (const { root: roots = root, file, controls = null, entry = null, keeps = false } of cases) {
		const what = `${file}${entry ? ` ${entry}` : ""}${controls ? ` ${JSON.stringify(controls)}` : ""}`;
		const story = path.join(roots, "ReplicatedStorage", "Stories", file);
		const name = `case-${index++}`;
		const [scene, { answer, left }] = await Promise.all([
			run(name, roots, "--story", story, "--time", "0.2", ...(controls ? ["--controls", JSON.stringify(controls)] : []), ...(entry ? ["--story-entry", entry] : [])),
			mount(name, roots, story, { controls, entry }),
		]);
		assert.equal(scene.status, "ok", `${what}: ${scene.failure}`);
		assert.equal(answer.status, "ok", `${what}: ${answer.failure}`);
		const layout = compareLayout(answer.nodes, scene, 1, [answer.target[0], answer.target[1]]);
		assert.ok(layout.ourNodes > 0, `${what}: the render shows something`);
		assert.deepEqual([layout.studioNodes, layout.exact, layout.extraNodes, layout.contentMismatches, layout.propMismatches], [layout.ourNodes, layout.ourNodes, 0, 0, 0], `${what}: ${JSON.stringify(layout.rows.slice(0, 5))}`);
		assert.equal(left, keeps ? undefined : "0", `${what}: the unmount takes the story down`);
	}
	// A table that is no story: Studio's mount fails with the engine's reason (it used to show nothing and be scored)
	const story = path.join(root, "ReplicatedStorage", "Stories", "NoStory.story.luau");
	const [scene, { answer }] = await Promise.all([run("none", root, "--story", story), mount("none", root, story, {})]);
	assert.deepEqual([scene.status, answer.status, answer.failure], ["error", "error", scene.failure]);
	assert.match(answer.failure, /unsupported story format/);
	// A fixture or a model needs no story host: an edit there leaves its script, and so its kept capture, as it was
	const options = { pathParts: [], width: 800, height: 400, background: [46, 46, 46], time: 0.2 };
	for (const other of [{ fixtureSource: "return function() end" }, { modelB64: "AAAA" }]) assert.doesNotMatch(MOUNT_LUAU({ ...options, ...other }), /MountStory/);
} finally {
	fs.rmSync(dir, { recursive: true, force: true });
}
console.log(`compare stories: ok (${cases.length} mounts by compare's script and by render show the same GUI: UI Labs, Flipbook and Hoarcekat stories, storybooks, groups, --controls)`);
