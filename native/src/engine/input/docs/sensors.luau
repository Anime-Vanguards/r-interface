-- A mobile device's motion sensors as Roblox's API reference states them (create.roblox.com/docs/reference/engine/classes/
-- UserInputService), run on a touch device with an accelerometer and a gyroscope ("a component found in most mobile devices"):
-- a case per rule, the reference's sentence as its quote.
local UIS = UserInputService :: any

local function Sense(Kind, X, Y, Z)
	Send({ type = Kind, x = X, y = Y, z = Z })
	Frames()
end

-- What one connection to `Event` gets while `Body` runs
local function Heard(Event, Body)
	local Got = {}
	local C = Event:Connect(function(...)
		table.insert(Got, table.pack(...))
	end)
	Body()
	C:Disconnect()
	return Got
end

Case("UserInputService.DeviceAccelerationChanged", "acceleration: An InputObject, with a UserInputType of Enum.UserInputType.Accelerometer and Position that shows the force of gravity on each local device axis", function()
	Eq(UIS.AccelerometerEnabled, true, "AccelerometerEnabled")
	local Got = Heard(UIS.DeviceAccelerationChanged, function()
		Sense("acceleration", 0.5, -1, 0.25)
	end)
	Eq(#Got, 1, "DeviceAccelerationChanged count")
	Eq(Got[1][1].UserInputType, Enum.UserInputType.Accelerometer, "UserInputType")
	Eq(Got[1][1].Position, Vector3.new(0.5, -1, 0.25), "Position")
end, { covers = { "UserInputService.AccelerometerEnabled", "Enum.UserInputType.Accelerometer" } })
Case("UserInputService:GetDeviceAcceleration", "An InputObject describing the device's current acceleration, with Position representing the acceleration force on each local device axis", function()
	Sense("acceleration", 0.25, 0.5, -0.75)
	Eq(UIS:GetDeviceAcceleration().Position, Vector3.new(0.25, 0.5, -0.75), "Position")
	Sense("acceleration", 0, -1, 0)
	Eq(UIS:GetDeviceAcceleration().Position, Vector3.new(0, -1, 0), "Position after the next change")
end)
Case("UserInputService.DeviceGravityChanged", "gravity: An InputObject with a Position property that shows the force of gravity on each local device axis", function()
	local Got = Heard(UIS.DeviceGravityChanged, function()
		Sense("gravity", 0, 0, -1)
		Sense("gravity", 1, 0, 0)
	end)
	Eq(#Got, 2, "DeviceGravityChanged count")
	Eq(Got[2][1].Position, Vector3.new(1, 0, 0), "Position")
end)
Case("UserInputService:GetDeviceGravity", "An InputObject describing the device's current gravity vector, with Position representing the force of gravity on each local device axis", function()
	Sense("gravity", 0, -1, 0)
	Eq(UIS:GetDeviceGravity().Position, Vector3.new(0, -1, 0), "Position with the back of the device down")
end)
Case("UserInputService.DeviceRotationChanged", "Position represents the new rotation ... and Delta represents the change in rotation ... cframe: A CFrame representing the device's current orientation", function()
	Sense("rotation", 0, 0, 0)
	local Got = Heard(UIS.DeviceRotationChanged, function()
		Sense("rotation", 0, math.pi / 4, 0)
		Sense("rotation", 0, math.pi / 2, 0)
	end)
	Eq(#Got, 2, "DeviceRotationChanged count")
	local Object, Frame = Got[2][1], Got[2][2]
	Near(Object.Position.Y, math.pi / 2, "Position's Y")
	Near(Object.Delta.Y, math.pi / 4, "Delta's Y")
	Near((Frame.LookVector - Vector3.new(-1, 0, 0)).Magnitude, 0, "the CFrame's LookVector after a quarter turn")
end)
Case("UserInputService:GetDeviceRotation", "A tuple containing two properties: The delta describing the amount of rotation that last happened, and the CFrame of the device's current rotation relative to its default reference frame", function()
	Eq(UIS.GyroscopeEnabled, true, "GyroscopeEnabled")
	Sense("rotation", 0, 0, 0)
	Sense("rotation", math.pi / 2, 0, 0)
	local Object, Frame = UIS:GetDeviceRotation()
	Near(Object.Delta.X, math.pi / 2, "Delta's X")
	Near((Frame.LookVector - Vector3.new(0, 1, 0)).Magnitude, 0, "the CFrame's LookVector after a quarter turn up")
end, { covers = { "UserInputService.GyroscopeEnabled" } })
