//! When a played place's handlers run: as its file saves `Workspace.SignalBehavior`, and at once where the file saves none.

use serde_json::json;

use super::clouds_tests::Places;
use super::materials_tests::opened;

/// The order one side's handlers ran in
const ORDER: &str = r#"
local function order()
	local seen = {}
	local folder = Instance.new("Folder")
	folder.Changed:Connect(function() table.insert(seen, "Changed") end)
	folder.Name = "Other"
	table.insert(seen, "written")
	task.wait()
	return table.concat(seen, " ")
end
"#;

#[test]
fn a_played_places_handlers_run_as_its_file_says_and_at_once_where_it_says_nothing() {
    let places = Places::new("r-interface-play-signals");
    let script = |class: &str, body: &str| {
        format!(r#"<Item class="{class}" referent="{class}"><Properties><string name="Name">{class}</string><ProtectedString name="Source"><![CDATA[{ORDER}{body}]]></ProtectedString></Properties></Item>"#)
    };
    let item = |class: &str, inside: &str| format!(r#"<Item class="{class}" referent="{class}"><Properties><string name="Name">{class}</string></Properties>{inside}</Item>"#);
    let server = script("Script", r#"workspace:SetAttribute("Server", order())"#);
    let client = script(
        "LocalScript",
        r#"
local gui = Instance.new("ScreenGui")
local frame = Instance.new("Frame")
frame.Size = UDim2.fromOffset(300, 50)
frame.Parent = gui
gui.Parent = game.Players.LocalPlayer:WaitForChild("PlayerGui")
local own = order()
while not workspace:GetAttribute("Server") do
	task.wait()
end
frame.Name = "Order " .. own .. ", " .. workspace:GetAttribute("Server")
"#,
    );
    let (at_once, deferred) = ("Changed written, Changed written", "written Changed, written Changed");
    for (name, saved, wanted) in [("none", None, at_once), ("default", Some(0), at_once), ("immediate", Some(1), at_once), ("deferred", Some(2), deferred)] {
        let saved = saved.map(|mode| format!(r#"<token name="SignalBehavior2">{mode}</token>"#)).unwrap_or_default();
        let text = format!(
            r#"<roblox version="4"><Item class="Workspace" referent="Workspace"><Properties><string name="Name">Workspace</string>{saved}</Properties></Item>{}{}</roblox>"#,
            item("ServerScriptService", &server),
            item("StarterPlayer", &item("StarterPlayerScripts", &client))
        );
        let mut host = places.play_words(&opened(&places.write(name, &text, false)));
        let scene = host.handle(&json!({"cmd": "scene"})).unwrap();
        let shown = scene["scene"]["nodes"].as_array().unwrap().iter().find_map(|node| node["name"].as_str()?.strip_prefix("Order ").map(str::to_string));
        assert_eq!(shown.as_deref(), Some(wanted), "{name}");
    }
}
