// Live Play: the scenario runner's two players, then a project with a different screen and camera on each client.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { PNG } from "pngjs";
import { play, session } from "../play/run.mjs";
import { HERE, loadScenarios } from "../play/scenarios.mjs";

if (!process.env.R_INTERFACE_BIN || !existsSync(process.env.R_INTERFACE_BIN)) {
	console.log("play-roster: no R_INTERFACE_BIN to run; skipped");
	process.exit(0);
}
const engine = resolve(process.env.R_INTERFACE_BIN);
const scenario = loadScenarios().scenarios.find(s => s.group === "Several players" && s.name === "two clients");
const result = await play(scenario, { engine }, readFileSync(join(HERE, "probes.luau"), "utf8"));
assert.deepEqual(result.lines, [`${scenario.steps[0].label}: 2 players, 2 characters`], JSON.stringify(result));

const dir = mkdtempSync(join(tmpdir(), "r-interface-play-roster-"));
const json = file => JSON.parse(readFileSync(file, "utf8"));
const args = ["--project", dir, "--place", "start", "--headless", "--session", "--offline", "--no-snapshots", "--out", dir];
async function evaluate(game, side, source) {
	const reply = await game.send({ cmd: "eval", side, source });
	assert.equal(reply.status, "ok", JSON.stringify(reply));
	return reply.values;
}

try {
	writeFileSync(join(dir, "r-interface.json"), JSON.stringify({
		places: [{ name: "start", roots: ["first"] }, { name: "end", roots: ["second"] }],
		placeIds: { first: 1001, second: 2002 },
	}));
	const server = join(dir, "first", "ServerScriptService");
	const client = join(dir, "first", "StarterPlayer", "StarterPlayerScripts");
	for (const folder of [server, client, join(dir, "second", "ServerScriptService")]) mkdirSync(folder, { recursive: true });
	writeFileSync(join(server, "Reports.server.luau"), `
game:GetService("StarterPlayer").LoadCharacterAppearance = false
local Spawn = Instance.new("SpawnLocation")
Spawn.Anchored = true
Spawn.Size = Vector3.new(100, 1, 100)
Spawn.Parent = workspace
local Report = Instance.new("RemoteEvent")
Report.Name = "Report"
Report.OnServerEvent:Connect(function(Player, Kind, Value)
	Player:SetAttribute(Kind, Value)
end)
Report.Parent = game:GetService("ReplicatedStorage")
`);
	writeFileSync(join(client, "Screen.client.luau"), `
local Players = game:GetService("Players")
local Me = Players.LocalPlayer
local Report = game:GetService("ReplicatedStorage"):WaitForChild("Report")
local Gui = Instance.new("ScreenGui")
Gui.ResetOnSpawn = false
Gui.Parent = Me:WaitForChild("PlayerGui")
local Panel = Instance.new("Frame")
Panel.Size = UDim2.fromScale(1, 1)
Panel.BackgroundColor3 = if Me.UserId == 2 then Color3.new(1, 0, 0) else Color3.new(0, 0, 1)
Panel.Parent = Gui
workspace.CurrentCamera.CameraType = Enum.CameraType.Scriptable
workspace.CurrentCamera.FieldOfView = 50 + Me.UserId
workspace:SetAttribute("Mine", Me.UserId)
game:GetService("UserInputService").InputBegan:Connect(function(Input)
	if Input.KeyCode == Enum.KeyCode.K then Report:FireServer("Key", true) end
end)
local Steps = 0
game:GetService("RunService").Heartbeat:Connect(function()
	Steps += 1
	if Steps == 60 or Steps == 68 then
		local Count = 0
		for _, Player in Players:GetPlayers() do
			if Player.Character and Player.Character.Parent then Count += 1 end
		end
		Report:FireServer("Seen", string.format("%d/%d/%d", workspace:GetAttribute("Mine"), Steps, Count))
	end
end)
`);
	// User 1 is taken by the peer. The first client must keep its assigned id of 2 even when it travels alone.
	const file = join(dir, "roster.json");
	writeFileSync(file, JSON.stringify([
		{ identity: { name: "First" }, device: { viewport: [480, 270] } },
		{ identity: { name: "Second", userId: 1 }, device: { viewport: [320, 180] } },
	]));
	const flag = join(dir, "flag");
	const game = session(engine, [...args, "--client-profile", `{"playerScripts":false};${file}`], process.env);
	const reports = `
local Players = game:GetService("Players")
local A, B = Players:GetPlayerByUserId(2), Players:GetPlayerByUserId(1)
return A:GetAttribute("Seen"), B:GetAttribute("Seen"), A:GetAttribute("Key"), B:GetAttribute("Key") or false`;
	try {
		const ready = await game.ready;
		assert.ok(ready.features.includes("players"), JSON.stringify(ready));
		assert.deepEqual(ready.viewport, [480, 270]);
		await game.send({ cmd: "step", frames: 64, events: [{ type: "key", key: "K", down: true }] });
		assert.deepEqual(await evaluate(game, "server", reports), ["2/60/2", "1/60/2", true, false]);
		await game.send({ cmd: "step", frames: 8, display: true, dt: 1 / 120 });
		assert.deepEqual(await evaluate(game, "server", reports), ["2/68/2", "1/68/2", true, false]);
		assert.deepEqual(await evaluate(game, "client", 'return game.Players.LocalPlayer.UserId, workspace:GetAttribute("Mine")'), [2, 2]);
		await game.send({ cmd: "step" });
		const saved = await game.send({ cmd: "flag", dir: flag });
		assert.equal(saved.type, "flag", JSON.stringify(saved));
		const shot = PNG.sync.read(readFileSync(join(flag, "screenshot.png")));
		assert.deepEqual([shot.width, shot.height], [480, 270]);
		assert.deepEqual([...shot.data.subarray(4 * (135 * 480 + 240), 4 * (135 * 480 + 241))], [255, 0, 0, 255]);
		assert.equal(json(join(flag, "recording", "camera.json")).at(-1).fov, 52);

		await evaluate(game, "server", `
local First = game.Players:GetPlayerByUserId(2)
local Options = Instance.new("TeleportOptions")
Options:SetTeleportData({Stage = 3})
task.spawn(function()
	game:GetService("TeleportService"):TeleportAsync(2002, {First}, Options)
end)`);
		const next = await game.send({ cmd: "step", frames: 6 });
		assert.equal(next.teleport?.placeId, 2002, JSON.stringify(next));
		assert.deepEqual(await evaluate(game, "client", "return game.PlaceId, game.Players.LocalPlayer.UserId, game.Players.LocalPlayer.Name, #game.Players:GetPlayers()"), [2002, 2, "First", 1]);
		assert.deepEqual(await evaluate(game, "server", `
local Players = game.Players:GetPlayers()
local Join = Players[1]:GetJoinData()
return #Players, Players[1].UserId, Join.SourcePlaceId, #Join.Members, Join.Members[1], Join.TeleportData.Stage`), [1, 2, 1001, 1, 2, 3]);
	} finally {
		await game.close();
	}
	const replay = session(engine, ["--replay", flag, "--session", "--out", join(dir, "replay")], process.env);
	try {
		assert.equal((await replay.ready).same, true);
		assert.deepEqual(await evaluate(replay, "server", reports), ["2/68/2", "1/68/2", true, false]);
	} finally {
		await replay.close();
	}
	const duplicate = JSON.stringify(Array(2).fill({ identity: { userId: 7 } }));
	const bad = spawnSync(engine, ["play", ...args, "--client-profile", duplicate], { encoding: "utf8", windowsHide: true, timeout: 60000 });
	assert.notEqual(bad.status, 0);
	assert.match(bad.stderr, /roster entries 1 and 2 are both user 7/);
	assert.doesNotMatch(bad.stdout, /"type":"ready"/);
	console.log("play-roster: two live clients, first client input and recording, replay, teleport and invalid roster passed");
} finally {
	rmSync(dir, { recursive: true, force: true, maxRetries: 10 });
}
