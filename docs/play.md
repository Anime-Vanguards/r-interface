# Playing a place (`r-interface play`)

`r-interface play` opens a window and plays a place as a Roblox client does: the place's own scripts run on a server and a client
in this process, your keyboard, mouse, gamepads and touchscreen reach the client live, r-object (`r-object`)
draws the 3D world and r-interface draws the GUI over it, at your display's rate.

```sh
r-interface play path/to/default.project.json        # a Rojo project
r-interface play path/to/project-folder              # a folder with a default.project.json
r-interface play path/to/place.rbxl                  # a place file
r-interface play --project <dir> --place <name>      # a project's place (r-interface.json), as r-interface render takes it
```

`node cli/r-interface.mjs play ...` and `r-interface play ...` are the same command.

## What runs

- **The engine:** r-engine runs a loopback server and client in one process, as `--run-context loopback`
  does without a harness: the server's scripts start, the player joins, the client's scripts start (StarterPlayerScripts,
  the PlayerGui's LocalScripts), and the client steps by the wall clock: a frame's Heartbeats as a client's and one render
  step per frame shown. A frame that runs long is one long frame for the client, as on a Roblox client.
- **Roblox's default player scripts** come with the place, as with a Roblox client: the PlayerModule (its camera and
  controls), PlayerScriptsLoader, RbxCharacterSounds and a character's Animate, each where the place has none of its own.
  The engine reads them from your Roblox Studio install (`R_INTERFACE_ROBLOX_CONTENT` names its `content` folder; under WSL,
  `play` finds the one installed on the Windows side) and says once when it finds none. A client profile with
  `"playerScripts": false` leaves them out.
- **Assets that scripts load** (the animations the default Animate plays, a game's own, sounds, the images and meshes
  scripts read) are downloaded without signing in, so the public ones need no setup; one that is not public is said in
  the output. `--offline` downloads none, and an animation then plays with no length. `R_ENGINE_ASSET_WORKER` names a
  program that downloads them instead
  ([its protocol](https://github.com/Anime-Vanguards/r-engine/blob/main/docs/engine.md#external-asset-worker-protocol-r_engine_asset_worker)).
- **Physics** is on (`--physics off` turns it off). The client moves its own character, as a Roblox client does: the
  PlayerModule's controls walk it through `Player:Move` (WASD, a stick, the touch thumbstick) and the camera follows.
- **Unemulated members:** what a script uses and the engine does not emulate answers a stand-in value and is reported once;
  `--unemulated error` (or `R_ENGINE_UNEMULATED=error`) makes every use raise `<Class.Member> is not emulated` in the script
  instead, each with a `missing` line of its own
  ([the engine's options](https://github.com/Anime-Vanguards/r-engine/blob/main/docs/cli.md#engine-options)).
- **The world:** each frame the engine's recorder hands what changed in the world to `r-object`'s live scene, which draws it as
  `r-object video` draws a recording of the same run at that moment, from `Workspace.CurrentCamera` as the client's scripts
  left it at the frame's render step. SurfaceGuis, BillboardGuis and name tags draw as `r-object` draws them, by r-interface in this
  process. The world's built-in files (`rbxasset://`) come from the Roblox Studio install r-interface reads its own from
  (`R_INTERFACE_ROBLOX_CONTENT`, else the one it finds); `R_OBJECT_ROBLOX_CONTENT` names another for the world.
- **The GUI:** the client's PlayerGui, Roblox's top bar and player list, as `r-interface render --mode play` draws them.
- **Sounds** play on the engine's clock as a 0.747 client's do (`IsPlaying`, `TimePosition`, loops, `Ended`; a Sound
  the server plays plays on the client too), and a recording's sound log carries them to `r-object video`'s sound track
  ([below](#recordings)). Nothing is heard while the place plays.
- **Teleports** of the player to another place of the project go there ([below](#teleports)). Any other fails as it
  does in a Studio play test: `TeleportAsync` raises `Unable to look up the experience of the teleport destination.`,
  to a reserved server too, and fires neither `OnTeleport` nor `TeleportInitFailed`; `ReserveServer` returns a new
  access code and an empty private server id. A game's teleport fails at once instead of
  waiting out its own timeout on its loading screen. A `--server-harness` answers them instead.
- **What could not be loaded** is said on stderr when it fails: `r-interface play: asset left out of the world: ...`
  for the world's, then with a count while frames go on without it, and `r-interface play: image left out of the GUI:
  <instance>: <asset>: <why>` for a GUI's image, on the screen or on a SurfaceGui or BillboardGui, once. An image still downloading is not said. A headless session loads images
  when it draws (`screenshot`, or a `step` with `"draw":true`). `stats` has them all under `times.notDrawn`;
  `R_INTERFACE_PLAY_LEFT_OUT=0` turns it off.
- **A frame behind:** the world and the GUI of the frame the engine stepped last are drawn, each on a thread of its own,
  while the engine steps the next one. The window shows the engine's frame before the one it just stepped, and a frame
  takes about as long as the slowest of the three instead of their sum. `R_INTERFACE_PLAY_PIPELINE=0` steps each frame, then
  draws it.
- **Hot script functions run as native code** on x86-64, the client's and the server's: a function called 16 times, or
  a loop past 64 turns, compiles while the engine counts the same work as when it interprets it. r-interface's own chunks and
  the engine's Luau stay interpreted. `R_ENGINE_DISABLE_WORK_JIT=1` interprets everything.
- **The server steps at 60 Hz:** the window steps the place's server once 1/60 s has gathered, by the time gathered,
  and the client every frame. A frame of 16.7 ms or longer steps both, as `--headless`, `--replay` and record runs
  always do. `R_INTERFACE_PLAY_FIXED_SERVER=0` steps the server with every frame.
- **Input** goes through r-interface's input layer, the rules measured against Studio and a 0.747 client
  ([interaction.md](interaction.md)):
  - keys and text (the modifier keys as the left ones: a window can't tell the sides apart);
  - mouse buttons, the wheel and movement; while `UserInputService.MouseBehavior` is `LockCenter` or
    `LockCurrentPosition` the window locks and hides the cursor and the client gets the mouse's movement;
    `MouseIconEnabled` false hides it (it reads true until a script turns it off, as on a client). While the Developer
    Console or the MicroProfiler is open the mouse is the window's: never locked, the cursor shown. The pointer over the
    console, and a press or the wheel outside the game's frame (the MicroProfiler's panel), are the window's too;
  - gamepads (buttons as `ButtonA` ... `DPadRight`, both sticks), through the `gilrs` crate;
  - a touchscreen's touches as fingers 0 to 9. With `--device touch` and no touchscreen, the mouse is finger 0.

## Not yet

- **Saved terrain** is not drawn: a place file keeps its voxels in `SmoothGrid`, a format Roblox does not document. The
  cells scripts fill, the server's and the client's, are drawn with their edits.
- **A change to `Workspace.GlobalWind`** also moves the particles already in the air, to where they would be had the new
  wind blown all along.
- **Sound** is not heard: the window has no audio output (Sounds still play, [above](#what-runs)).
- **Roblox's menu:** the top bar's menu button highlights under the pointer and on a click, but no menu opens.

## Options

The options r-interface's other commands take, with the same names: `--project`, `--place`, `--roots`, `--rojo`, `--mount`,
`--snapshot`, `--player`, `--device desktop|touch|gamepad|phone`, `--client-profile`, `--viewport WxH` (the GUI's size,
default 1600x900), `--scale S` (device pixels per GUI pixel, default 1), `--physics on|off`, `--offline`, `--verbose`.

To play with several players, pass a [client profile roster](render.md#several-players-in-one-run), for example
`--client-profile '[{},{}]'` for two clients or `--client-profile players.json` for a file containing the array.
Each entry runs its own client scripts, GUI and device on one loopback server. A later entry can set `joinAt` in
seconds of server time. Each fixed step or display frame advances the server once, then every joined client in
roster order. The window's separate 60 Hz server clock applies only to a single client.

The first entry owns the window and its viewport, local input, client evals, screenshots and recordings. Other
clients run their scripts and exchange events with the server. Play has no screen switch or separate input channel
for them. Use `r-interface render --render-client` for a different player's view of a single moment.

`--roblox-cookie` lets this run use your Roblox cookie or account broker for private assets, as
`ROBLOX_ASSET_DELIVERY_USE_COOKIE=1` does ([assets.md](assets.md#roblox-cookie-roblosecurity)); without either, none is used. An Open Cloud API key
needs no option: the GUI's private images and the world's private meshes and textures are read with it ([assets.md](assets.md#open-cloud-api-key)).
And:

| Option | |
|---|---|
| `--quality <1-21>` | Draw the world as a Roblox client at that graphics quality level does (`r-object render --quality`), and the screen GUI's `ViewportFrame`s for that level; default 21 |
| `--session` | Programs drive the session over stdio (below) |
| `--headless` | No window: the session's commands step the frames, `1 / --fps` seconds of the engine's clock each (implies `--session`) |
| `--script-timeout <seconds>` | Limit a script running without yielding on the server or any client. Defaults to `R_ENGINE_SCRIPT_TIMEOUT`, then 10 seconds. Set to `0` to disable. Waiting for the next command costs no script time. |
| `--fps <n>` | A headless run's frame rate (60) |
| `--out <dir>` | Where screenshots and recordings go (`play/`) |
| `--vsync off` | Present frames uncapped instead of at the display's rate |
| `--fullscreen` | The window covers the screen (F11 switches) |
| `--flags <dir>` | Where F8 saves a flag's bundle (`<out>/flags`) |
| `--replay <bundle>` | Play a flag's bundle again, headless, to its moment ([below](#flags-and-replays)) |
| `--play-profile` | Record a profile from the window's first frame ([below](#profiles)) |
| `--play-profile-dir <dir>` | Where profiles go (`<out>/profiles`) |
| `--play-profile-pc-status <file>` | A JSON file another program keeps current about the PC, copied into a profile's PC samples |
| `--snapshot <place>=<file>` | The snapshot of the project's place `<place>`: for the place the run starts in (`--place`) and a teleport's ([below](#teleports)) |
| `--requests <module.luau>` | A Luau module that answers the server's requests first ([below](#teleports)) |

## Teleports

A place's server that teleports the player (`TeleportService:TeleportAsync` with the player in its list) sends it to the
place it names, as a Roblox client goes:

- **The request goes through.** The server's requests reach a handler of r-interface's (the engine's `Context.OnRequest`, in place
  before the place's scripts start): `ReserveServer` answers an access code, and a `TeleportAsync` the playing player is in
  to a place of the project comes back as it does with a harness that lets it through (a `TeleportAsyncResult` where the
  options name a private server).
- **The target place opens.** A frame after the request came back, the place closes and the project's place whose place
  id is the teleport's opens with the same options, its own `--place` and its snapshots (`--snapshot <place>=<file>`; a
  plain `--snapshot` is the start place's). A place's id is the game's own data, as the engine reads it for a run of that
  place: r-interface.json's `placeIds` for the place's root, else the Studio project's `studioPlaceId`. Only a project's places are
  candidates: a run of a place file or a Rojo project file has no other place to go to.
- **The player arrives as a teleport brings it.** The new run's client profile says where the player came from
  (`game.placeId` and `game.privateServerId` the target's; `joinData` the source place and game, the players teleported
  together and the options' teleport data). The new server's `Player:GetJoinData()` answers it and the client's
  `TeleportService:GetLocalPlayerTeleportData()` its `TeleportData`. A reserved server's `game.PrivateServerId` is an id
  of the access code's.
- **A teleport that cannot go fails** as in a Studio session with no web (above): a place id no place of the project
  has, say. r-interface play's output names the project's places (`r-interface play: a teleport to place id <id> fails as with no web`).
- **A session** sees the frame that followed a teleport: its reply's `teleport` says where it went (`placeId`, `place`,
  `privateServerId`), and the output goes on from the new place. Time starts again at 0 there.

Play follows only the first player. The previous session closes for everyone, and the first player keeps their
identity in the destination. A request that includes several players keeps its list in `joinData.Members`, but Play
doesn't start a group at the destination or keep the old server running. The new place's data stores start as a new run's do
(empty, or the client profile's `data`), so a game that saves a player in one place and loads it in the next sees a new
player there.

`--requests <module.luau>` answers the server's requests before r-interface does: a Luau file that returns its handler,
`function(Request)`, run on the server as a ModuleScript (with `game`, as the place's scripts have it). It gets each
request a harness's `Context.OnRequest` handler gets (the engine's docs/engine.md: the data stores, MessagingService,
teleports and HttpService's `GetAsync`, `PostAsync` and `RequestAsync`) and answers as one does: nil to go on, a string
to fail the request with, or an HTTP request's response (`{ StatusCode, Body, Headers }`). That is the way to play a game
that calls a web service of its own, with a local stand-in for it.

```sh
r-interface play --project <dir> --place lobby --snapshot lobby=lobby.rbxl --snapshot game=match.rbxl --requests matchmaking.luau
```

## While playing

| Keys | |
|---|---|
| Ctrl+Shift+F1 | Stats: summary. FPS, the frame time graph, memory, instances, deferred jobs |
| Ctrl+Shift+F2 | Stats: render. Each part of the frame now, at p50 and p95, and its share |
| Ctrl+Shift+F3 | Stats: network. The loopback's server and client, the world's stream to r-object |
| Ctrl+Shift+F4 | Stats: physics. Whether it runs, its step and the engine's buckets |
| Ctrl+F6 | The MicroProfiler: every scope of each frame on one time axis (Ctrl+P pauses it) |
| F7 | Start a profile, or end the one recording and save it ([below](#profiles)) |
| F8 | Flag this moment: saves a bundle, then asks for a note (Enter keeps it, Esc leaves it empty) |
| F9 | The Developer Console: the client's or the server's output, each kind in its colour and an error's stack under it, filtered by kind (Output, Info, Warnings, Errors; a member the engine does not emulate shows with the warnings) and by text |
| F11 | Full screen on or off |

The keys are Roblox's own for its stats panes, MicroProfiler and Developer Console; the game's scripts don't get them.

### Stats

The panes stack at the top left of the game's view; each opens and closes on its key. The summary's graph shows the last 180 frames,
one bar each, split into the frame's parts bottom to top:

| Part | What it times |
|---|---|
| `r-engine` | the engine's frame: the input, the step (the server's and the client's, physics and scripts), the PlayerGui's layout and export |
| `bridge` | the frame's change handed from the engine's recorder to r-object's live scene |
| `live scene` | r-object resolving the world at the frame's moment |
| `r-object draw` | r-object drawing the world |
| `r-interface GUI` | r-interface making the GUI's scene ready, then drawing it |
| `present` | the rest of the frame: the window's own work and the wait for the display |

Lines mark 60 and 30 FPS. A frame that took at least twice the median and 8 ms more is a spike: a red ▲ over its
bar, the largest written beside it. Hover a bar for its breakdown. The render pane splits `r-engine` further: input, step,
and GUI layout and export; the physics pane lists the step's buckets (heartbeat, deferred, timers, tweens and the rest).

The world and the GUI are drawn on threads of their own, beside the engine's step: their parts in the graph are what the
frame waited for them past the step (the world's draw counted from its end); the render pane's `live scene` and `r-object
draw` rows are the world's whole times. The numbers are each frame's own; nothing is smoothed or averaged away. Closed,
the overlay costs nothing: it reads no counts and draws nothing, and the MicroProfiler records only while it is open.
The engine steps the server and the client together, so the step is one number for both.

A development build also shows its FPS all the time, at the top right of the game's view. Compile r-interface with
`R_INTERFACE_DEV_BUILD=1` in the environment to get one; the published builds never show it.

### On a desktop of its own

A check that must not disturb someone working at the PC can run the window on a Windows desktop of its own (made with
`CreateDesktop`, the process started with `STARTUPINFO.lpDesktop`): nothing of it shows on a monitor, it can't take the
keyboard focus, and only messages posted to its window reach it. `r-interface play` notices that its desktop isn't the one on
the monitors and leaves alone what that desktop shares with it: the window opens inactive, reads no gamepads, and never
grabs or moves the cursor (a locked mouse's point is held all the same). It draws and presents as on a monitor, and its
screenshots, flags and profiles come from its own frames; as no display paces a present there, with vsync it waits out
the monitor's rate itself. `R_INTERFACE_PLAY_OWN_DESKTOP=0`: it behaves as on the monitors.

Drive it with window messages posted to it (`WM_KEYDOWN`/`WM_KEYUP` with the key's scan code, `WM_CHAR`,
`WM_MOUSEMOVE`, the buttons', `WM_MOUSEWHEEL`): winit translates them as it does real input. That desktop's mouse is
never over the window, so each move that enters it is followed by a leave: post a press with a move to its point just
before it, a click's press and release together. A locked mouse's raw motion has no window message:
`R_INTERFACE_PLAY_INPUT_SCRIPT=<file>` (for tests; off unless set) reads lines added to that file each frame, and a line
`{"motion": [dx, dy]}` is that motion, given in where winit's device events come in. `tools/play/hidden_desktop.py`
does both halves: `run` starts a command on a desktop of its own, and its `Window` posts the messages.

## Flags and replays

F8 saves the moment as a bundle in `--flags` (`<out>/flags`), a folder named by its UTC time and frame
(`20261205-141502-f5321`):

| File | |
|---|---|
| `bundle.json` | the moment (frame, game time), the note, the run's options, the build (r-interface's version and commit, the engine's and r-object's commits, the executable) |
| `screenshot.png` | the frame as shown, the GUI over the world |
| `inputs.jsonl` | every frame from the run's first: the time it covered, the input that went in and the server's step |
| `timings.json` | the last 15 s of frames, each with its split and counts |
| `output.json` | the last 15 s of output lines |
| `recording/` | the run's recording, which `r-object video` draws ([Recordings](#recordings)) |
| `note.txt` | the note typed after F8 |

```sh
r-interface play --replay <bundle>                   # replay.png, replay.json, replay-diff.png when it differs
r-interface play --replay <bundle> --session         # then a session from that frame on
r-interface play --replay <bundle> --rojo copy/default.project.json
r-interface play --replay <bundle> --project copy
```

`--replay` opens the bundle's place with its options, from the folder the run started in, plays the input log
headless to the moment and writes the frame into `--out` (default `<bundle>/replay`): `replay.png`, `replay.json`
(whether it matches the bundle's screenshot, how many pixels differ and by how much) and, if they differ,
`replay-diff.png` (the replay dimmed, every differing pixel red). Each frame of the log is stepped with the time it
took in the window, so a replay is the run's frames, not a fixed rate's, and the server steps on the frames it stepped
on in the window (`inputs.jsonl` logs each frame's server step; a bundle without them steps the server every frame).
With `--session` the session's commands go on from the moment.

To try a different copy, give one project with `--rojo <file>`, `--project <file.project.json>` or
`--project <dir>`. Replay runs from the selected file's folder or the selected directory, even if the original
folder is gone. Relative project, bundle and `--out` paths start in the folder where you run the command.
The bundle stays unchanged. Replay keeps its input, timing, place name and other options. A directory uses
the usual project place selection, so a bundle with explicit roots, mounts or instances needs a Rojo file
instead. Leave place and mount options off the replay command. An invalid selection stops the replay.

## Profiles

F7 starts a profile and F7 again ends it; closing the window ends it too. `--play-profile` starts one with the window, so
it covers the opening. While it records, a red `REC` mark with the time shows at the top right of the frame. It saves
with no prompt into `--play-profile-dir` (`<out>/profiles`), a folder named by its UTC time, and writes that folder's
path into `latest.txt` there. A short line on screen says where.

A profile is written as it goes: a crash or a killed process leaves a profile that replays up to its last written
frame (its `play-profile.json` then has no `ended`). An hour costs about 300 MB on disk (half of it the screenshots).

| File | |
|---|---|
| `play-profile.json` | when and why it started (`key`, `launch`), how it ended (`key`, `closed`; none: cut short), the run's arguments, options, environment and build, the input files' identity, the window's size and scale |
| `inputs.jsonl` | every frame from the run's first, in every place the run was in (`seg`), even when the profile started later, with the work each side's clock took in (`clocks`) and the asset files that arrived before it and those it asked for that were not there (`fetches`): what a replay plays |
| `segments.jsonl` | each place: its options, the wall clock, zone and random seed its engines started with, its fast-boot frames, the work its opening's clocks took in and the modules it prefetched |
| `frames.jsonl` | every frame of the span: its time, its split (r-engine, step, r-object, r-interface, present) and counts, and the profiler's own cost |
| `output.jsonl` | every output line of the span, with its place |
| `checkpoints.jsonl` | a checkpoint each second of game time and at each screenshot: instance counts, heaps and Luau work of both sides, the output count, the camera and the GUI scene's hash |
| `scenes/` | the GUI's scene whole at the first two checkpoints: where a replay that differs usually differs first; the replay writes its own there into its `--out` (`scene-s<place>-f<frame>.json`) to compare node by node |
| `shots.jsonl`, `shots/` | the frame as shown every 60 s (`R_INTERFACE_PROFILE_SHOT_SECONDS`), after up to 10 hitches and at the end; each costs a frame drawn again (100-300 ms), so they are few, and a replay writes any frame's (`--frames`). A window takes one only when everything it shows has loaded; else its line says `dropped` and no frame waits for it |
| `pc.jsonl` | the PC every 250 ms: CPU load, the heaviest other processes, free RAM, the GPU's clock, the GPU memory the window uses and the budget the system gives it (`vram`: past 90 % of it the world's assets are left out), and `--play-profile-pc-status`'s file |
| `unemulated.json` | the members the engine does not emulate that the run touched |
| `recording/` | with `R_INTERFACE_PROFILE_RECORDING=1`, the last place's recording ([Recordings](#recordings)): about 2 MB a second |
| `README.txt` | these commands |

```sh
r-interface profile report <profile>                  # p50/p95/p99 by stage, the worst frames and the PC then, errors; report.txt, report.json
r-interface profile replay <profile>                  # from boot through the span, headless; every checkpoint and screenshot checked
r-interface profile replay <profile> --frames 0:900,1:120 --to 1:4000 --out <dir>   # PNGs of chosen frames, stop early
r-interface profile replay <profile> --exe <other r-interface.exe> --time          # another build, timed per frame (frames.jsonl)
r-interface profile replay <profile> --app-root <copy> --out <dir>  # Node CLI only, replay against a saved app folder
r-interface profile compare <a> <b> [--strict-align] [--json]  # two profiles or replays, by stage
```

The optional recording follows the live world's stream. When `recording/summary.json` says
`skipScreenGui: true`, the recording omits PlayerGui ScreenGuis. Using it for `r-object cost` misses their
work and textures. Set `R_ENGINE_TYPED_DELTA=0` before launching play to include them in a new recording.
The profile and its replays keep this flag under `recording`. It applies to the exported recording only.
Older recordings without the flag have unknown coverage.

Reports and comparisons show `guiDrawn` as the GUI worker's time. It can overlap the world draw.
The measured frame time already includes any wait for the worker.

By default, compare keeps the last row for each (segment, frame) and compares the intersection,
or all retained rows on each side when there is no overlap. Missing or invalid keys and timings still
default to zero in these exploratory statistics. Check the alignment summary before using them.

Use `profile compare <a> <b> --strict-align` for acceptance. It prints the same report and exits 1 if
alignment fails. Under `--json`, check `alignment.ok` and the exit status. Each side (`alignment.a`, `alignment.b`)
counts parsed nonblank rows before deduplication (`sourceRows`), rejected nonblank lines (`malformedLines`),
rows without unsigned integer keys (`invalidKeys`), extra occurrences of valid keys (`duplicateKeys`),
distinct valid keys absent on the other side (`unmatchedKeys`) and rows used for statistics (`usedRows`).
`missingStages` counts missing or nonnumeric values by stage over the source rows. Zero counts are omitted.
Every row needs numeric `ms` and every comparison stage supplied by either run. A numeric zero is present.
Any of these defects, a known mode difference, or mismatched simulation times fails alignment.
`alignment.commonKeys` counts shared valid keys. If either run supplies `time`, `alignment.timeMismatches`
counts common keys without equal numeric times. Unknown settings stay unknown. Check the device, workload
and replay verdict separately. An empty or unreadable input is an error.

With `--app-root` the Node CLI stages a copy of the replay inputs under `--out`, so even an older
`--exe` reads the saved app. It redirects the recorded working directory and absolute paths beneath it,
including the project, place and boot pack. Paths outside that directory still refer to the original files.
The copy must have the same directory layout. Omit the option for the original paths.
`R_INTERFACE_PROFILE_APP_ROOT=0` passes all arguments straight through to the binary as before.

A replay opens the run's first place with its options and environment, pins each place's wall clock and random seed
to the run's, and plays every logged frame as `--replay` does, the teleports included. It exits 0 when every
checkpoint and screenshot matched, 3 with the first frame that differs (`replay.json`), 1 when it failed; every checkpoint
it took is in its `checkpoints.jsonl`, so two replays compare in full. A screenshot the run dropped (its window's
assets still loading: its line in `shots.jsonl` has no file) is not checked; `replay.json` counts them (`droppedInRun`). A replay is the evaluator for a fix: replay the same profile with build A and build B (`--exe`, `--time`), `profile compare` the
two by stage, and the pixels stay identical unless the fix should change them.

The replay keeps the output it printed (`output.jsonl` in `--out`) and compares it with the run's line by line, up to where
it stopped: `replay.json`'s `output` names the lines the run printed and the replay did not (`missing`) and those only the
replay printed (`extra`), with their place, time and side; a line that moved in time is no difference there. Where the
replay first differs, `firstDifference` also carries the input the run gave that frame (`events`) and the first output line
that differs from there on (`output`). An engine fix that stops a spurious event shows up there as the game's warning about
it gone missing.

`replay.json`'s `seen` gives where each thing a player sees first differed (`gui`, `camera`, `shots`; null when it never
did), and `fields` every checkpoint field that differed, with its first frame and how many checkpoints: the GUI can stay the
run's long after the heaps, the Luau work or the output count first differ. The verdict line says the same.

After a change that knowingly makes the game do something else (an engine fix that stops a spurious event, say), the run
can no longer be matched exactly. One replay on the changed build then becomes the reference, and later builds are checked
exactly against it:

```sh
r-interface profile replay <profile> --out <ref>                     # on the changed build: the reference
r-interface profile replay <profile> --against <ref> --out <dir>     # a later build, checked against it
```

Every replay keeps what a reference needs in its `--out`: `replay.json` with the profile's identity (`profileId`, from its
`inputs.jsonl`) and the build that made it (`build`: r-interface's version, and its commit when `R_INTERFACE_BUILD_COMMIT`
names it; r-engine's and r-object's commits), `checkpoints.jsonl`, `clocks.jsonl` (each frame whose clocks or fetches
differed from the run's), `output.jsonl` and `shots/` (the frame drawn at each of the run's screenshots). `--against` checks
the checkpoints, the screenshots, those frames (one the reference had that this replay doesn't is a difference too) and the
output against the reference's, up to where the reference ended, and names the reference and its build. It refuses a replay of another profile and one made
before replays kept these.

A replay keeps what each frame left out of the world (`leftout.jsonl`: frame, reason, its class) and so does a reference.
Some of it depends on the moment, not the build: the GPU memory Windows gives the process (shared with other programs) ran
short, or a download failed for now (HTTP 5xx or 429, a time-out). A checkpoint or screenshot that differs in a frame where
one side left something out for such a cause and the other did not is marked `environment` (with what each side left
out, and a screenshot's differing `region`), and when every difference is so marked the replay exits 4: not proven
either way, never a match. Replay again on a quiet PC to decide. A difference in another frame counts as one (exit 3).

So that a CDN's passing failure cannot reach an exactness check at all, a reference can keep its downloads: made with
`--keep-store`, the replay downloads into `<out>/store` from empty. A replay `--against` a reference with a store then
starts from a copy of it in its own `<out>/store` (the reference's is never written) and downloads only what the
reference did not. A timed replay (`--time`) measures downloads and never starts from it, nor does `--no-seed` (a cold
run) or `R_INTERFACE_REPLAY_SEED_STORE=0`. `replay.json`'s `store` says which ran (`seeded`, `kept` or `own` and why), where,
and its size. A seeded replay downloads nothing more (`R_INTERFACE_REPLAY_STORE_ONLY=1`: r-object's and the GUI's asset downloads only, not
the game's HTTP), so an asset the reference could not download (a CDN's 502 during its run) falls back here as it did there. `--live-downloads` (or `R_INTERFACE_REPLAY_LIVE_DOWNLOADS=1`) still downloads what
the reference's store lacks, to check against live downloads. Plain play and the app download as always.

A replay also pins the GPU memory budget every room decision reads (r-object's `R_OBJECT_VRAM_BUDGET_MB`): the reference's
when checked against one, else the GPU's own memory. The budget Windows grants moves with other programs' use; pinned,
a replay leaves out the same assets whatever else runs. A frame where the system granted less than the pin while this
replay used more than 90 % of that grant counts as one that left something out for GPU memory (item above); a reference's
own grant entries are never read. `replay.json`'s `gpu` has the pin, the lowest grant and the
frames under it. `R_INTERFACE_REPLAY_GPU_PIN=0`: the system's budget, as the live app always uses.

Headless profile replay releases recording data after handing each sample to the
live scene. The scene can discard past changes once later frames no longer need
them. To compare with the original memory behavior, set `R_INTERFACE_REPLAY_HISTORY`
to `"1"` in the `env` section of a copy of `play-profile.json`. Interactive play,
F8 captures and recording exports still keep their history.

The window acquires a surface image before it presents. Headless replay has no surface, so it allows
two frames of GPU work in flight and waits for the older frame before it samples the next input.
The wait counts toward frame time. Replay also waits for the last submitted frame before reporting
the elapsed time. Set `R_INTERFACE_REPLAY_QUEUE=0` for the previous unlimited queue or
`R_INTERFACE_REPLAY_QUEUE=3` to allow a third frame. An explicit setting wins over the profile's saved value.
Use the same setting for both arms of a timing comparison. `replay.json` records the effective `queueDepth`,
`assetMode`, `replayMode` (timed or check) and `clockMode` (tape or live). Both `profile compare` and
`replay --against` warn when known settings differ. A warning alone leaves the replay verdict unchanged.

The window's own engine calls between frames, and a warm cache, charge each engine's work clock differently from a
replay's, so a replay reading its own clock would read `os.clock`, a step's dt and when a wait ends apart from the
run's in their last bits. A play window keeps the work its clocks take in at each reading (the emulator's clock tape),
each frame's in `inputs.jsonl` and the opening's in `segments.jsonl`, and a replay gives it back, so every clock and
step follows the run's; a frame that reads its clocks more or fewer times than the run's is the first difference. The
replay also prefetches the modules the run's opening prefetched, which move when the collectors run, and saves no list
of its own. A screenshot the GPU cannot draw during a replay (out of memory: another program's use) is named, not
counted as a difference.

Kill switches: `R_INTERFACE_PROFILE=0` (no profiles, and the places a run left keep no logs), `R_INTERFACE_PROFILE_PC=0`,
`R_INTERFACE_PROFILE_SHOTS=0`; `R_INTERFACE_PROFILE_RECORDING=1` adds the recording. `R_INTERFACE_PLAY_LIVE_FETCHES=0`: a window's scripts wait for an animation, image, mesh or sound while it downloads (else the file arrives between two later frames, and a replay gets it before the same frame); `R_INTERFACE_PLAY_CLOCKS=0`: a window keeps no clock work;
`R_INTERFACE_PROFILE_CLOCKS=0`: a replay reads its own clocks.

## Programs: `--session`

One JSON command a line on stdin; each reply is one line on stdout starting `@@R-INTERFACE ` (other lines are not replies). The
first reply is `ready`. A headless session lists `flag`, `replay` and `sound` in `features`, plus `players` when it
started more than one client, for programs
that need one ([tools/play](../tools/play/README.md)). The commands and input events are r-interface's live session's
([live-preview.md](live-preview.md)), plus play's own:

| Command | |
|---|---|
| `{"cmd":"frame","dt":0.0167,"events":[...]}` | Input, then a frame. Headless: whole frames of the fixed step covering `dt`, replied with the GUI's scene delta. In a window the events go into its next frame |
| `{"cmd":"step","frames":n,"dt":0.0167,"events":[...]}` | Headless: `n` whole frames at a fixed `dt` (default `1 / --fps`), the events in the first |
| `{"cmd":"screenshot","file":"x.png"}` | The frame as a PNG (default `<out>/screenshot-<time>.png`): the GUI over the world; `"layer":"world"` the world alone, `"layer":"gui"` the GUI alone (transparent where it draws nothing) |
| `{"cmd":"eval","side":"client","source":"return workspace.CurrentCamera.CFrame"}` | Luau on the `client` or the `server` at a game script's identity; its values as JSON (an Instance or a function as its `tostring`). Code that yields (`task.wait`, say) replies `"status":"yielded"` with an `id`; step on, and the reply to the `step` or `frame` it ends in has its result in `evals`: `[{"id":1,"status":"ok","values":[...]}]`, or `"status":"error"` with the `message` ([more](#evals-that-yield)) |
| `{"cmd":"record","action":"start"}`, `{"cmd":"record","action":"stop","out":"<dir>"}` | A recording `r-object video` draws (below) |
| `{"cmd":"stats"}` | The frame times so far: p50, p95, p99 and mean of the frame and of each part (`r-engine`, `bridge`, `r-object`, `r-interface`, `present`, and within them `input`, `step`, `gui`, `live`, `draw`); with `"reset":true` the times from then on start from none (to leave the start out) |
| `{"cmd":"flag","note":"..."}` | A flag's bundle of this moment, as F8 saves it, into `"dir"` or `--flags`; replied with its `bundle.json` and `dir` |
| `{"cmd":"console","open":true,"side":"server","search":"text"}` | In a window: opens or closes the Developer Console, shows the `client`'s or the `server`'s lines, filters them by text; replied with the rows it shows |
| `{"cmd":"overlay","panes":["summary","render"],"hover":"spike"}` | In a window: opens exactly the stats panes named (`summary`, `render`, `network`, `physics`), `"micro":true` the MicroProfiler; `hover` hovers the graph at `[x, y]` (the window's points), at its largest spike (`"spike"`) or with the pointer again (`null`). For programs and recordings |
| `{"cmd":"quit"}` | End the session |

To list GUI paths in a window with `--session` or in `--headless`, send this client command once the GUI has loaded.
In headless mode, use `step` to advance to that point first. The first entry in `values` lists the player's GUI objects,
including hidden ones.

```json
{"cmd":"eval","side":"client","source":"local paths = {} for _, obj in game.Players.LocalPlayer.PlayerGui:GetDescendants() do if obj:IsA('GuiObject') then table.insert(paths, obj:GetFullName()) end end return paths"}
```

Input events are at the window's points from its top-left corner, where a mouse on a Roblox client is. A GUI object is drawn
and clicked at its `AbsolutePosition` plus `GuiService:GetGuiInset()` in every ScreenGui, as on a client:
`AbsolutePosition` counts from below the top bar, and a ScreenGui that ignores the inset sits at (0, -inset) (the Play
scenario "GUI/inset button", [tools/play](../tools/play/README.md)).
For a button in an active `BillboardGui` in `PlayerGui`, send the press and release at its projected point.
This works as the first input in a headless session, on desktop and touch alike ([hit testing](interaction.md#hover-and-hit-testing)).

Headless `ready`, `step` and `frame` replies carry the run's `time` and any output since the last reply that carried it.
The first `ready` includes output from opening the place and, with `--replay`, from playing back the run. As in a
[live session](live-preview.md), `output.lines` holds the newest 5,000 lines in order and `output.skipped` counts
earlier lines the reader missed. With no new lines the reply omits `output`. A window prints the lines instead.
With the same commands a headless run draws the same frames.

A script that runs past the limit raises `Script timeout: exhausted allowed execution time`. The next reply carrying output includes the error and stack trace in `output.lines`. The session can keep stepping. The engine measures script work and uses the running thread's CPU time as a backstop.

### Evals that yield

```
{"cmd":"eval","source":"task.wait(1) return 5"}   ->  {"type":"eval","status":"yielded","id":1}
{"cmd":"step","frames":60}                        ->  {"type":"step","time":...}
{"cmd":"step","frames":30}                        ->  {"type":"step","time":...,"evals":[{"id":1,"status":"ok","values":[5]}]}
```

Any number can wait at once, on the client and the server; each has an `id` of its own, and each result is reported once.
A frame that fails (its reply is an `error`) carries `evals` too. In a window the frames run between the commands: a
result comes with the reply to the next `step` or `frame` command. Code that never ends is never reported: a `step`
doesn't wait for it, and `quit` ends the run with no reply for it. When the run teleports, the evals still waiting in the
place it left end with an error that says so.

### Recordings

`record stop` writes what `r-engine record` writes (`scene.rbxm`, `playback.json`, `events.json`, `camera.json`,
`summary.json`) and replies with `from` and `to`, the moments `record start` and `record stop` were asked at. A play
recording holds the run from its first frame, every frame's change as it was drawn (no tweens fitted, no key dropped);
draw the part you recorded with:

```sh
r-object video <out>/scene.rbxm --playback <out>/playback.json --camera-track <out>/camera.json --start <from> --duration <to - from>
```

At the moments `r-interface play` drew (each frame reply's `time`), the clip's world is the world play drew, pixel for pixel:

```sh
R_OBJECT_NO_GUIS=screen r-object video <out>/scene.rbxm --playback <out>/playback.json --camera-track <out>/camera.json \
  --keep-default-camera --times <time>,<time>,...
```

compared with `{"cmd":"screenshot","layer":"world"}` at those frames. `R_OBJECT_NO_GUIS=screen` leaves out the PlayerGui and
Roblox's own GUI, which play draws with r-interface (the `"layer":"gui"` screenshot is `r-interface render`'s frame), and
`--keep-default-camera` keeps a new Camera's first key, which play draws too. Give `r-object video` the network the
session had (`--offline` when play ran `--offline`): online, it downloads assets the live world never loaded, such as
the avatar's meshes on a cold cache, and draws them. SurfaceGuis and BillboardGuis can differ
by a few levels here and there: r-object draws the world GUIs a frame lacks together, and a GUI's pixels depend on what it
was drawn with, which differs between a frame drawn live and a video of several moments. With `R_OBJECT_NO_GUIS=1` on both sides
the two are the same pixel for pixel.

## Library: `r_interface::play`

A program that embeds r-interface (the `desktop` feature) plays a place with [`Play`](../native/src/play/mod.rs):

```rust
let options = r_interface::play::Options::parse(&["path/to/default.project.json".into()])?;
let gpu = std::sync::Arc::new(r_object::render::gpu::Gpu::new()?);
let mut play = r_interface::play::Play::open(&options, gpu)?;
play.input(serde_json::json!({"type": "key", "key": "W", "down": true}));
play.step(1.0 / 60.0, false)?;
let drawn = play.draw()?;            // the world and the GUI, textures on the device
let (width, height, rgba) = play.screenshot()?;
```

`input` takes the live session's event shapes, `step` steps a frame (`true`: as a window presents), `draw` gives the
world's and the GUI's textures on the device you gave, `screenshot` reads the frame back, and `eval`, `record_start`,
`record_stop` and `output` are the session's commands.
