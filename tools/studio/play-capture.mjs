#!/usr/bin/env node
// Play-mode comparison of a fixture that builds its own ScreenGuis (fixtures/screen-layers.luau): `r-interface compare`
// mounts in the edit datamodel, where Players.LocalPlayer is nil and one ScreenGui under CoreGui is captured.
// This starts a play session in the named Studio, runs the fixture in the client datamodel, captures the
// composed viewport and compares it with `r-interface render --all-layers --mode play`.
//
//   node tools/studio/play-capture.mjs --fixture fixtures/screen-layers.luau --studio <name> [--viewport 400x300]
//       [--background 20,20,26] [--time 1] [--out out/compare/<fixture>-play] [--reuse]
//
// In the play session the script hides the core interface (chat, player list, backpack and the rest) and puts one
// more ScreenGui under the PlayerGui, DisplayOrder -1000000 and covering the screen with the background colour:
// the world and the core interface would otherwise show between the layers. The compared area is the
// viewport's top-left --viewport logical pixels. Roblox keeps its two menu buttons on screen whatever a script
// asks: the viewport is captured once with the backdrop alone, in a colour of its own (255, 0, 255: the
// buttons are dark and translucent, and their rims would vanish on a dark background), and the pixels that are
// not that colour (the buttons) are left out of the comparison and counted as "masked". The session is stopped again
// whatever happens. --reuse compares the saved captures without starting Studio.
//
// Use a Studio session of your own (tools/studio/launch.mjs): a play session takes its window over. Starting play
// can raise Studio's window, so the foreground is guarded for the whole session (cli/studio.mjs guardStudioFocus).
import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { PNG } from "pngjs";
import { withStudioLock } from "../../cli/lock.mjs";
import { captureViewport, guardStudioFocus, listStudios, pickStudio, studioCaptureMethod } from "../../cli/studio.mjs";
import { restoreColourKey } from "../../cli/compare.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const args = {};
for (let i = 2; i < process.argv.length; i++) {
	const key = process.argv[i].replace(/^--/, "");
	args[key] = process.argv[i + 1] && !process.argv[i + 1].startsWith("--") ? process.argv[++i] : true;
}
if (!args.fixture || (!args.studio && !args.reuse)) {
	console.error("usage: play-capture.mjs --fixture <file> --studio <name> [--viewport WxH] [--background r,g,b] [--time s] [--out dir] [--reuse]");
	process.exit(2);
}
const fixture = path.resolve(args.fixture);
const name = path.basename(fixture, ".luau");
const [width, height] = String(args.viewport || "400x300").split("x").map(Number);
const background = String(args.background || "20,20,26").split(",").map(Number);
const seconds = Number(args.time || 1);
const out = path.resolve(args.out || path.join(ROOT, "out", "compare", `${name}-play`));
fs.mkdirSync(out, { recursive: true });

const bridge = (...parameters) => {
	const result = spawnSync(process.execPath, [path.join(ROOT, "tools", "studio-mcp.cjs"), ...parameters], { encoding: "utf8" });
	if (result.status !== 0) throw new Error(`studio-mcp ${parameters[0]} failed: ${(result.stderr || result.stdout).trim()}`);
	return result.stdout.trim();
};
const callTool = (tool, parameters) => {
	const file = path.join(out, "call.json");
	fs.writeFileSync(file, JSON.stringify(parameters));
	try {
		return bridge("call", tool, `@${file}`);
	} finally {
		fs.rmSync(file, { force: true });
	}
};
const clientLuau = (code, studio) => {
	const file = path.join(out, "client.luau");
	fs.writeFileSync(file, code);
	try {
		return bridge("luau", file, "--studio", studio, "--datamodel", "Client");
	} finally {
		fs.rmSync(file, { force: true });
	}
};
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

const readPng = file => PNG.sync.read(fs.readFileSync(file));
const writePng = (file, width, height, data) => fs.writeFileSync(file, PNG.sync.write({ width, height, data }));

async function capture() {
	const studios = await listStudios();
	// (a play session started in the wrong one of two takes another job's window over: pickStudio refuses a name that fits both)
	const studio = pickStudio(studios, args.studio);
	// A Studio on a desktop of its own (tools/studio/launch.mjs) is captured through the engine, but a play client
	// refuses to read its screenshot back (CreateEditableImageAsync: "cannot currently create editable image from
	// temporary texture id") and play mode has no edit datamodel to do it from
	if (studioCaptureMethod(args.studio) === "engine") {
		throw new Error("play-capture needs a Studio on the user's desktop (tools/studio/launch.mjs --user-desktop): a play session of a Studio on its own desktop cannot be captured losslessly");
	}
	return withStudioLock(`play-capture ${name}`, async () => {
		const stopGuard = guardStudioFocus(studio.name, 300000);
		callTool("start_stop_play", { studio_id: studio.id, is_start: true });
		try {
			// The client datamodel appears a moment after the session starts
			let ready = "";
			for (let attempt = 0; attempt < 40 && ready !== "ready"; attempt++) {
				await sleep(1500);
				try {
					ready = clientLuau(`local P = game:GetService("Players").LocalPlayer
return if P and P:FindFirstChildOfClass("PlayerGui") and game:IsLoaded() then "ready" else "waiting"`, studio.id);
				} catch {
					ready = "";
				}
			}
			if (ready !== "ready") throw new Error("the play session's client did not load");
			const source = fs.readFileSync(fixture, "utf8");
			const size = clientLuau(`local Players = game:GetService("Players")
local StarterGui = game:GetService("StarterGui")
for Attempt = 1, 50 do
	if pcall(function() StarterGui:SetCore("TopbarEnabled", false) end) then break end
	task.wait(0.1)
end
StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.All, false)
local Backdrop = Instance.new("ScreenGui")
Backdrop.Name = "RInterfaceBackdrop"
Backdrop.DisplayOrder = -1000000
Backdrop.IgnoreGuiInset = true
Backdrop.ResetOnSpawn = false
local Fill = Instance.new("Frame")
Fill.Size = UDim2.fromScale(1, 1)
Fill.BorderSizePixel = 0
Fill.Name = "Fill"
Fill.BackgroundColor3 = Color3.fromRGB(255, 0, 255)
Fill.Parent = Backdrop
Backdrop.Parent = Players.LocalPlayer.PlayerGui
task.wait(0.5)
local V = workspace.CurrentCamera.ViewportSize
return tostring(V.X) .. "," .. tostring(V.Y)`, studio.id);
			const viewport = size.split(/\s+/).pop().split(",").map(Number);
			if (!(viewport[0] >= width && viewport[1] >= height)) throw new Error(`the play viewport is ${size}, smaller than ${width}x${height}`);
			const scale = captureViewport(studio.name, Math.round(viewport[0]), Math.round(viewport[1]), path.join(out, "studio-chrome.png"), [1.5, 1, 1.25, 2, 1.75]);
			if (!scale) throw new Error("no Studio viewport of the play session's size was found to capture");
			clientLuau(`local Players = game:GetService("Players")
Players.LocalPlayer.PlayerGui.RInterfaceBackdrop.Fill.BackgroundColor3 = Color3.fromRGB(${background.join(", ")})
local Target = Instance.new("ScreenGui")
Target.Name = "RInterfaceStory"
Target.IgnoreGuiInset = true
Target.ResetOnSpawn = false
Target.Parent = game:GetService("CoreGui")
local Mount = (function()
${source}
end)()
Mount(Target)
task.wait(${seconds})
return "mounted"`, studio.id);
			captureViewport(studio.name, Math.round(viewport[0] * scale), Math.round(viewport[1] * scale), path.join(out, "studio-viewport.png"));
			fs.writeFileSync(path.join(out, "studio-capture.json"), JSON.stringify({ viewport, scale, fixture: path.relative(ROOT, fixture), background, time: seconds }, null, "\t"));
			return scale;
		} finally {
			callTool("start_stop_play", { studio_id: studio.id, is_start: false });
			await sleep(1500);
			const guard = await stopGuard();
			if (/FOREGROUND TAKEN|ON SCREEN/.test(guard)) console.error(`play-capture: Studio raised a window during the play session (parked, foreground handed back):
${guard.trim()}`);
			if (/NOT GUARDED/.test(guard)) console.error(`play-capture: ${guard}`);
		}
	});
}

const scale = args.reuse ? JSON.parse(fs.readFileSync(path.join(out, "studio-capture.json"), "utf8")).scale : await capture();
const rendered = path.join(out, "r-interface");
const render = spawnSync(process.execPath, [path.join(ROOT, "cli", "r-interface.mjs"), "render", "--fixture", fixture, "--all-layers", "--mode", "play", "--viewport", `${width}x${height}`, "--scale", String(scale),
	"--time", String(seconds), "--background", background.join(","), "--out", rendered], { encoding: "utf8" });
if (render.status !== 0) throw new Error(`r-interface render failed: ${render.stderr || render.stdout}`);
// (the capture holds Studio's RGB(13, 11, 12) as transparent black)
const readCapture = file => {
	const png = readPng(file);
	restoreColourKey(png);
	return png;
};
const studio = readCapture(path.join(out, "studio-viewport.png")), chrome = readCapture(path.join(out, "studio-chrome.png")), ours = readPng(path.join(rendered, "render.png"));
const w = Math.round(width * scale), h = Math.round(height * scale);
if (ours.width !== w || ours.height !== h) throw new Error(`the render is ${ours.width}x${ours.height}, expected ${w}x${h}`);
const crop = Buffer.alloc(w * h * 4, 255), diff = Buffer.alloc(w * h * 4, 255);
let over = 0, largest = 0, exact = 0, masked = 0;
for (let y = 0; y < h; y++) {
	for (let x = 0; x < w; x++) {
		let worst = 0, button = false;
		for (let c = 0; c < 3; c++) button ||= chrome.data[(y * chrome.width + x) * 4 + c] !== [255, 0, 255][c];
		for (let c = 0; c < 3; c++) {
			const a = studio.data[(y * studio.width + x) * 4 + c], b = ours.data[(y * w + x) * 4 + c];
			crop[(y * w + x) * 4 + c] = a;
			worst = Math.max(worst, Math.abs(a - b));
		}
		if (button) {
			masked++;
			diff.set([0, 0, 96], (y * w + x) * 4);
			continue;
		}
		if (worst === 0) exact++;
		if (worst > 2) over++;
		largest = Math.max(largest, worst);
		diff.fill(Math.min(255, worst * 8), (y * w + x) * 4, (y * w + x) * 4 + 3);
	}
}
writePng(path.join(out, "studio.png"), w, h, crop);
writePng(path.join(out, "diff.png"), w, h, diff);
const report = { fixture: path.relative(ROOT, fixture), width: w, height: h, scale, masked, exactPercent: +(100 * exact / (w * h - masked)).toFixed(4), over2: over, largest };
fs.writeFileSync(path.join(out, "report.json"), JSON.stringify(report, null, "\t"));
console.log(`${name} (play) ${w}x${h} over2=${over} largest=${largest} exact=${report.exactPercent}% masked=${masked}`);
