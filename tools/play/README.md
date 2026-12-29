# Play scenarios

The parity page's "Play sessions" category (`tools/parity-page/`) shows what is left before `r-interface play` plays a place as a Roblox
client does, end to end. Each case is a scenario: a test place played headless with inputs at set frames, and a list
of steps, each read on the client at a set frame. The same scenario played on a real Roblox client is the truth. A
scenario matches when every step reads as it did on the client; its results page shows a square per step.

A scenario counts in Play only. When one of its steps differs because of a case that fails in another category (a
r-engine probe, a physics scenario, an r-object frame), the step's row links to that case (`causes.json`), so the page shows
everything left for play without counting anything twice.

## Files

- `scenarios.json`: the groups and the scenarios. A scenario has a `group`, a `name`, `frames`, its `events` (each at
  frame `f`: a `key`, a `mouse` move, delta, `down` or `up`, a `wheel` notch, a gamepad `pad` connect, `button` or
  `stick`, a `touch`, typed `text`, or an `act` the place's scripts carry out; a `client:` act runs on the client, such as
  `client:walk-forward` and `client:walk-stop` (Humanoid:Move each frame), `client:jump` (Humanoid.Jump) and
  `client:prompt-hold-begin`/`-end` (ProximityPrompt:InputHoldBegin/End), so Studio can record those scenarios with no input) and its `steps` (each at frame `f`: a
  `label`, a `probe` with its `args`, and `tol`, how far each number in its line may be off). `place` (`playground`,
  `roblox-scripts`, `no-character` or `relay`), `device` (`touch`), `inputs` (what else its Roblox client had, as `{ "keyboard": true, "mouse": true }`), `viewport`, `note` (why a step reads what it reads), `clients` and `needs` (`studio`, `r-object`, `sound` or `players`)
  are optional.
- `probes.luau`: what the steps read, the functions of a `Probe` table. Each returns one line and never yields. Both
  sides run this file as it is: a capture on the client and `run.mjs`'s `eval` in r-interface play.
- `place.luau` writes the test places in `places/` from the scripts in `place/` (`lune run tools/play/place.luau`), as
  XML (`lune run tools/play/place.luau <folder> binary` writes binary copies):
  - `playground.rbxlx` has a floor, a SpawnLocation, a wall with a ClickDetector, a ladder, a ProximityPrompt, a
    Sound, a ScreenGui with a button and a text box, a second ScreenGui that resets on spawn, and a Tool. Its scripts
    are the client's log of input, GUI and character events (`PlayLog`), the server's log and the actions scenarios
    ask of it (`PlayServer`), and its own controls (`PlayerModule`): walking, jumping and a camera built on the same
    engine calls as Roblox's.
  - `roblox-scripts.rbxlx` is the same place without the controls, so the client adds Roblox's own player scripts.
  - `no-character.rbxlx` is `roblox-scripts.rbxlx` with `Players.CharacterAutoLoads` off: nobody spawns on their own.
  - `relay.rbxlx` uses the playground's controls on a small platform. J scores a point in two displays. Only the round
    display resets on spawn. The two buttons in the scrolling list are one window height apart, so a click at the same
    point can reach a different button after scrolling. A separate ticket exchange uses one client and one server.
    Edit `place/Relay.client.luau` and `place/Relay.server.luau`, then regenerate the places from the repository root.
- `run.mjs` plays the scenarios in `r-interface play --headless --session` and writes what each step read.
- `data/studio/play/<group>/<name>.json` holds the client's lines. The oldest captures show what each step read on a
  headless Roblox 0.747 client running its core scripts, on a frame clock, with the events sent through
  VirtualInputManager. Each scenario played in a session of its
  own, twice, and its file was written only where the two sessions read the same. No new ones are taken this way, and
  these no longer count as Roblox's answer: a capture counts only once it names an allowed source in a `source` field
  (`studio-public-api <file>`, a Studio recording through documented APIs, or `studio-automation <file>`, one
  maintainers made with our own automation tool, which the page names as such). Until Studio records a scenario again, it
  isn't measured, however well r-interface play agrees with the old capture.
- `causes.json`: `{ "<group>/<name>": { "<step label>": [{ "engine", "category", "group", "case" }] } }`. The
  collector checks each against the site it names, and a case that site doesn't have stops the collect. A step's row
  shows only the causes that still fail.

Beside the Play row, the page scores input and play against Roblox's documentation (`native/src/engine/input/docs/`,
`tools/parity-page/README.md`). An enum item's documented Value, Name and EnumType are checked on a row of their own,
"Input and play enum values"; that lookup covers no enum item in the "Input and play API" row, where an item counts only
once a behaviour case names it (a KeyCode in an `InputBegan` case, a CameraType in a camera walk).

## Probes

`studio-probes.luau` holds the behaviours no scenario covers, a case each in their Play group. A probe runs on the client once its
character has stood for a second and returns one line. It sends its own keys and mouse through the documented
`UserInputService:CreateVirtualInput()`, so the same text runs in a Studio play test and in r-interface play. `probe-cases.json` says how each
runs: its place, what the server does first (`probe-setups.luau`), how far a number may be off (`tol`, as a step's), its `device`,
`viewport` and `clients` as a scenario's (the probe runs on the first client), the `events` no VirtualInput sends (a gamepad's, as a
scenario's, each at frame `f` counted from the start of the probe's text, whose first second is standing), `"character": false` in a
place that spawns none, what the player chose in Roblox's menu, which no script can choose (`settings`, the client profile's), and, for one nothing can record, why (`left`), which the page shows. `covers` names the documented members a probe checks: each matches on the page's
"Documented members" rows when the probe does. That is how a value Roblox lists and never gives is measured: the probe tries every way
there is, and the two lines agree that none gives it. `data/studio/play/probes.json` holds Studio's lines, each from takes that agree within that tolerance.
`run.mjs` plays every recorded probe (`--probes`: every one that can run), and a probe matches when r-interface play's line reads as
Studio's. One without a line from Studio isn't measured, nor is one whose takes disagree by more than the tolerance: the file then
keeps every take's line (`disagree`) and no `line`.

A scenario and a probe run at a 1920x1080 viewport unless the scenario names another: the view the Studio recordings are taken at.

## Relay checks

The four scenarios played in Relay are scored like the others. `npm test` also plays them without Studio's lines: the test checks
the scripts embedded in the place and prints each step, and fails on startup or probe errors, a missing line, a yielding probe or
an unfinished ticket exchange. Each gets a fresh session.

```sh
node tools/tests/play-relay.mjs native/target/release/r-interface.exe
```

- **Round score after respawn** presses J, asks the server to reload the character and scores again. The probe reads
  the character marker and both score labels. This goes beyond checking which screens exist.
- **Claim a ticket** sends a request through `PlaySetup`. The client handles the returned event by invoking `Claim`
  twice with the same ticket. The listener waits for replies while the probe reads the event count, ticket and replies.
- **Round controls** presses and releases J with the `InputContext` enabled, disabled and enabled again. The scores
  come from `InputAction.Pressed` and the release count from `InputAction.Released`.
- **Scroll and activate** clicks at one point before and after wheel input. The probe reads the canvas offset and
  each button's `Activated` count.

The prompt hold and cancellation check is in `studio-probes.luau` and the Shift lock check with Roblox's player scripts. Neither
runs in Relay.

## How a step is read

Frame 0 is the first frame after which `Probe.ready()` holds: the character is in the world, the place's log is
listening, and its controls are loaded. On the client it also waits for the top bar, which the client's core scripts
build a second or two after it joins; by then the character has long stood where it spawned. r-interface play has the top bar
from the start, so there frame 0 waits instead for the character to stand at rest (`Probe.settled()`): a character
moves for a few frames after it spawns (on the playground's spawn its Humanoid lifts it 0.49 studs over about 15
frames). The client's and the server's logs are marked read after frame 0's steps. A
frame's events go in before that frame, and its steps are read after it: in r-interface play as the session's `eval` between
frames, and on the client in a render step bound after every other one. A step's line is its label, a colon and what
its probe returned. Two lines match when their words are the same and each number is within the step's tolerance.

## Run it

```sh
node tools/play/run.mjs --engine native/target/release/r-interface.exe --out out/play/play.json [--only "Character/walk"]
node tools/parity-page/collect.mjs --records <the Rust tests' records, with play.json> --out parity.json --results results.json --siblings <site>
```

`run.mjs` plays offline unless `--online`. Public CI runs it on every push with the r-interface the tests built, before
`collect.mjs`. With an r-interface that has no `play` command, each scenario's first step reads "r-interface play is not
built".

## Scenarios that need Studio, r-object or a feature r-interface play lacks

- **Roblox's player scripts** (the PlayerModule, the character's Animate) come only from a Studio install, and their
  source is never committed or downloaded here. Public CI has no Studio, so the scenarios that need them
  aren't measured there unless our own PC has played them: `tools/parity-page/check-installed.mjs` (group `play-studio`)
  plays them with `--roblox-content`'s player scripts on a PC with Studio installed and commits only each case's result and step
  counts, and the page counts them from that while it is current. `--roblox-content <Studio's content folder>` plays them where Studio is installed. The playground's own controls exercise the same engine calls in every run.
- **Built-in sound levels** depend on audio samples from the Studio install. A probe that reads them declares
  `"needs": "studio"` and runs in the same `play-studio` group, still offline. A probe that only times playback
  can use the known track length and runs in public CI.
- **Several players** use `"needs": "players"` and `"clients": 2` (up to 64). The runner passes that many client
  profiles to Play. Events and probes go to the first client. The session's `ready` reply lists `players` when it
  started several clients. A missing feature (`players` or `sound`) fails the scenario at its first step.
- **The Frame group** compares r-interface play with r-object, not with Roblox, so it doesn't apply to the parity page, which
  leaves it out of the total. It compares the world r-interface play draws with `r-object video`'s frame of the same run's recording, drawn with
  the session's network (`--offline` unless `--online`) so both sides draw the same assets. It needs
  r-object (`--r-object <r-object>`), which public CI doesn't build here, so it shows "needs r-object" there.
