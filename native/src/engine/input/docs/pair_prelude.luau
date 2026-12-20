-- (docs_pairs.rs: `Side` is "Server" or "Client", `Only` the case this pair runs; `Tell(name, value)` leaves a value the other side
-- reads with `Told(name)`; `OnRequest` on the server answers its scripts' requests of Roblox's services; `Saved(service,
-- property, enum, item)` on the server, before its first wait, is what the place file holds of a property no script can write)
local Players = game:GetService("Players")

local function New(Class, Props, Parent)
	local Object = Instance.new(Class)
	for Name, Value in Props or {} do
		Object[Name] = Value
	end
	Object.Parent = Parent
	return Object
end

local function Show(Value)
	return if type(Value) == "string" then string.format("%q", Value) else tostring(Value)
end

local function Eq(Got, Want, What)
	if Got ~= Want then
		error(string.format("%s: got %s, want %s", What or "value", Show(Got), Show(Want)), 2)
	end
end

local function Near(Got, Want, What, Slack)
	local Apart = if typeof(Got) == "Vector3" then (Got - Want).Magnitude else math.abs(Got - Want)
	if not (Apart <= (Slack or 0.01)) then
		error(string.format("%s: got %s, want %s", What or "value", Show(Got), Show(Want)), 2)
	end
end

local function Is(Value, What)
	if not Value then
		error((What or "condition") .. " does not hold", 2)
	end
end

-- Waits until `Read()` gives a value that is neither nil nor false, and gives it
local function Until(Read, What, Seconds)
	local Start = os.clock()
	local Waited = 0
	while true do
		local Value = Read()
		if Value then
			return Value
		end
		Waited += task.wait()
		if Waited > (Seconds or 10) then
			error(`{What or "what was waited for"} never came ({math.floor((os.clock() - Start) * 1000)} ms)`, 2)
		end
	end
end

-- The player, once it joined (a server's)
local function Joined()
	return Players:GetPlayers()[1] or Players.PlayerAdded:Wait()
end

-- The player's character, once it is in the Workspace
local function Spawned(Player)
	return Until(function()
		local Character = Player.Character
		return Character and Character:IsDescendantOf(workspace) and Character
	end, "the character", 15)
end

-- A floor and a place to spawn on
local function Place()
	New("Part", { Name = "Floor", Anchored = true, Size = Vector3.new(200, 2, 200), Position = Vector3.new(0, -1, 0) }, workspace)
	return New("SpawnLocation", { Name = "Spawn", Anchored = true, Size = Vector3.new(12, 1, 12), Position = Vector3.new(0, 0.5, 0), Duration = 0 }, workspace)
end

-- A case with a server: the documented member it checks, the docs' sentence, and each side's part (one left out has nothing to do).
-- `Options` as a Case's (prelude.luau): known, covers, studio.
local Count = 0
local function Served(Page, Quote, Parts, Options)
	Count += 1
	local Opts = Options or {}
	if Opts.studio then
		Quote ..= ` [Studio answers otherwise: {Opts.studio}]`
	end
	Register(Page, Quote, Opts.line or debug.info(2, "l"), Opts.known, if Opts.covers then table.concat(Opts.covers, ",") else nil)
	if Count ~= Only then
		return
	end
	local Body = Parts[Side]
	if not Body then
		Ended(true)
		return
	end
	task.spawn(function()
		local Ok, Message = pcall(Body)
		Ended(Ok, if Ok then nil else tostring(Message))
	end)
end
