# Parity page

A static site, published to GitHub Pages from main: the share of this repository's parity cases that match Roblox in
its public CI, one level per page. The engine's page lists its categories, a category's page its groups, a group's
page its cases, and a case with results has a page of them: a square per result, green where it matches Roblox and red
where it differs, then Roblox's line beside the engine's for each that differs. Each of the three repositories (r-engine,
r-object, r-interface) publishes its own site; the tabs at the top of every page link to the other two.

## Files

- `collect.mjs`: this repository's part. It reads what CI's parity tests wrote and writes `parity.json` (and, in r-engine,
  the probes' results; in r-interface, the Play scenarios' steps, `tools/play/README.md`). The comment at its top says which
  tests, and what a case and a match are. r-engine and r-interface test theirs in `collect.test.mjs`.
- `members.mjs` (r-interface): the documented API an "API coverage" category counts. Each `data/docs/scope-<area>.json`
  names classes, members and enums; `members.mjs --docs <creator-docs checkout>` writes their documented members to
  `data/docs/members-<area>.json` (names only). A member matches only when a case taken from the documentation names it
  (its page, or its `covers`) and passes; every other member is a miss. `--enum-cases input` writes
  `native/src/engine/input/docs/enums.luau`, a case per enum item of `scope-input.json` with the value the reference gives
  it; run it again after changing that scope's enums. Those cases score their own row only: a value check is a lookup,
  so an enum item counts in API coverage only once a behaviour case names it (`LOOKUP_RECORDS` in `collect.mjs`).
- `installed.mjs`, `check-installed.mjs` (r-interface's command): the maintainers' run of the cases the public run can't check, below.
- `render.mjs`, `build.mjs`, `page.css`, `page.js`, `test.mjs`: the site itself. They are the same in all three
  repositories, so change them in all three together.

The workflow (`.github/workflows/ci.yml`) runs the tests with a records folder set, then `collect.mjs` and
`build.mjs`, and keeps the site as the `parity-page` artifact. On a push to main the `pages` job publishes it. That
job checks out nothing and has only `pages: write` and `id-token: write`. A failed publish does not fail the run: it
leaves an error at the top of the run's page, and the live page stays as it was. The repository variable
`PARITY_PAGE=off` turns publishing off.

A push to main that changes this folder also starts `.github/workflows/parity-page.yml`, which rebuilds the site
from the `parity.json` and `results.json.gz` it already publishes and puts it live in a minute or two, without waiting
for the tests.

## Adding a docs file

A new file of documented cases, `native/src/engine/input/docs/<file>.luau`, names its group on the page itself, in the
comments at its top, before any code:

```lua
-- parity-page: category=play-docs group="Teleport options"
```

`category` is the id of one of `CATEGORIES`' categories in `collect.mjs`, and `group` the group's name there; its record is
`docs-<file>`. `device=touch` runs the file on a touch device and `cases=apart` each case in an engine of its own (as
`docs_each` does). The Rust test `docs_files_with_a_marker_as_documented` (in `docs_tests.rs`) runs every file with a marker, and
`collect.mjs` adds its group after the category's own (`markedGroups`, `withMarkedGroups`), so a new file needs neither a
test in `docs_tests.rs` nor a row in `CATEGORIES`, and files added at the same time never edit the same line. `CATEGORIES`
keeps the groups from before the markers: don't add rows to it. A group that is in `CATEGORIES` and has a marker too
must say the same in both, and a marker that is misspelled, below the code, or names no category stops the collect. A
file that needs a device these can't describe (insets, a phone's screen) keeps a test of its own in `docs_tests.rs`
with `docs_on` and a row in `CATEGORIES`, and no marker: the marker test refuses a file that a test of its own runs too.

## Cases the public run can't check

A case is a match, a miss, or **not run here**: the run behind the page could not check it, and the page says what it lacked. A case not
run here is listed apart from the misses, but every share counts it as not matching, so it never raises one; each row gives the three counts apart ("N match · M differ", then
"K not run here" on a line of its own), a category's page lists the reasons with how many each kept out, and a group's page lists the
cases with their reasons below the matching ones. A case with no Roblox answer yet (not recorded in Studio) is still a miss: that gap is
in the recordings, not in the run.

The public run lacks three things. Roblox Studio's player scripts, which some documented cases run with. Studio's fonts: it downloads open
copies of four families (`tools/studio-recordings/fonts.mjs`), and they measure some text differently from Studio's own files (the open
Source Sans Pro gives other glyph positions than Studio's), so a Studio recording with text is not scored there. And most of Studio's
captures, which stay in the private repository, so most pictures are not scored there either.

The maintainers' run checks those cases on a PC with Studio installed, with its fonts and every capture, online with a state
folder of its own, so a font face counts only where that run fetched it (`tools/studio-recordings/README.md`):

```sh
node tools/parity-page/check-installed.mjs --studio <version>
```

runs the groups that have no current record (`--all`: every group; `--group <id>`: one) and writes `data/parity/installed.json`, which is
committed. `docs-<file>` groups are documented cases whose CI record says they did not run for lack of an install (`needs` and `not_run`);
`studio-<area>` groups are the Studio recordings of an area that the public run can't score (a scene's values where it has text, its
picture where it has one), run on this checkout's release build; the `play-studio` group is the Play scenarios and probes that run
Roblox's player scripts, which come only from the install's content folder (`R_INTERFACE_ROBLOX_CONTENT`), played on that build. Each
group holds its cases' results (pass, fail, or that the maintainers' run could not run or score it either, with why) and their counts
(values, pixels or steps that match, of how many), r-interface's
commit, the r-engine and r-object pins, Studio's version, the date and a digest of each of its sources. Results and counts only: no values, captures,
pixels, fonts, font measures or lines read in a session. `--list` shows what is current. `installed.mjs` has the format.

- `collect.mjs` counts a case from that file only where the public run could not check it. A case that run checked keeps its result.
- The page marks each case from that run ("maintainers' run"), gives their number apart and names each run by its commit and date.
- A group is stale once the r-engine or r-object pin or one of its sources changes: its case file, the test helpers it shares, or a folder of the code its
  cases run through (for a `studio-<area>` group: the area's recordings, the tool that scores them and r-interface's code; for
  `play-studio`: the scenarios, probes and places, Studio's answers to them, the tool that plays them and r-interface's code). `GROUPS` in
  `check-installed.mjs` names them. A stale group's cases are not run here again until the command is run again, with why, and
  `collect.mjs` prints them, so a record can't go stale silently.
- The merge train keeps it current: after a batch passes, when `--list` names a stale group, it runs the command on the build that batch
  made and lands the new record with the batch. The seven studio groups take about two minutes together then, `play-studio` about as
  long, the docs groups no time (they read the batch's own test records); nothing runs when every group is current. A record made on another Studio build than the one the
  train is set to is made again on that build, every group of it.
- A digest is of the text the repository publishes, so the command and the page's build get the same one from any checkout of it.

## Run it locally

```sh
node tools/parity-page/collect.mjs --records <dir> --out parity.json [--results results.json] --repo <owner>/<repo> --commit <sha>
node tools/parity-page/build.mjs --data parity.json --out site/<repo> [--results results.json] [--frames <dir>]
node --test tools/parity-page/
```

(r-object's `collect.mjs` takes `--logs <dir>` instead of `--records`, and only r-engine's and r-interface's write results.) Serve
`site/` over HTTP to follow the links between levels: a folder's link opens its `index.html` there. Every page reads
without scripts; `page.js` only shows a tapped result square's line on a touch screen, which shows no titles.

## parity.json (schema 1)

```json
{
	"schema": 1,
	"engine": "r-engine",
	"repo": "<owner>/<repo>",
	"commit": "<sha>",
	"version": "0.19.0",
	"measured": "2026-12-03T12:00:00Z",
	"categories": [{
		"id": "physics",
		"name": "Physics",
		"match": "One sentence: what counts as a match.",
		"roblox": "Roblox Studio 0.747, default solver",
		"how": ["How it is measured, a paragraph each."],
		"groups": [{
			"name": "drop",
			"total": 38,
			"match": 2,
			"failing": [{ "name": "cube", "path": "tools/physics/scenarios/drop/cube.luau", "line": 12, "note": "error" }],
			"passing": [{ "name": "ball", "path": "tools/physics/scenarios/drop/ball.luau" }]
		}]
	}]
}
```

A category's `match` is the sentence its page opens with, and `roblox`, when given, follows it. `how`, when given, is
the detail behind that sentence (the rule, what it is measured against, its checks): the page links it as "How it's
measured", a page of its own.

A category's bar is the sum of its groups. `failing` may list fewer cases than `total - match`, and `passing` (which
older data does not have) fewer than `match`; the page says how many it leaves out. A failing case may give `match`
and `total` instead of a `note`: how many of its results (or frames: `unit`) match Roblox, of how many. The page then
draws it as a small bar with its share. `path` and `line` link a case's results page to its source at `commit`.
A case with `"installed": { "studio": "...", "date": "...", "commit": "..." }`, matching or not, was checked in the maintainers' run
named, on a PC with Studio installed (below). A group may also list `notRun`: cases the run behind the page could not check, each
`{ "name": "...", "reason": "..." }` with what it lacked ("not run here"), and `unscored`: cases it does not score, in the same form (a
scene whose Roblox frames cannot decide it, say). Neither is in `total`, but a
share counts the cases not run here as not matching (`match` of `total` plus their number), so they never raise it; only
unscored cases stay out of it; the pages count them apart, and the group's page
lists them below the scored cases with their reasons. A group that scores nothing has `total` 0: with cases not run here it is a 0% bar, with only
unscored ones it reads "N not scored" in place of a bar.
`build.mjs` refuses data that does not validate (`validate()` in `render.mjs`).

## Results (results.json)

```json
{
	"schema": 1,
	"engine": "r-engine",
	"commit": "<the same sha as parity.json's>",
	"categories": { "scripts": { "Client": { "animation_clips": {
		"lines": ["Roblox's first line", "..."],
		"differ": [[17, "r-engine's line in place of line 17"], [40, null, [{ "site": "r-object", "href": "rendering/fog/#bloom", "label": "r-object › Rendering › fog › bloom" }]]]
	} } } }
}
```

A case's `lines` are Roblox's, in order, and `differ` lists the ones the engine did not print, by index, each with
the engine's line printed in its place (`null` where it printed none), and may name what causes the difference: failing
cases on one of the three sites, each linking to a folder of that `site` (a group's page, with `#<case>` for the
case's row there). They must add up to the case's counts in `parity.json`, and a matching case has no `differ`
entries; `build.mjs` refuses results that do not (`validateResults()`), and publishes them gzipped as
`results.json.gz`. parity.json stays counts only.

A case's results may also carry `frames`: pictures of what it compares (the Roblox client's frame, the engine's,
their difference), each `{ "src": "<group>/<case>.client.webp", "width": 320, "height": 180, "caption": "Roblox client" }`
with `src` a path inside a frames folder. The case's page shows them after its lines at their own pixel size.
`build.mjs --frames <dir>` names that folder and copies into the site's `frames/` exactly the files the results show;
it refuses results whose frames it cannot find there.

## Bar colors and the README picture

A bar's color is its standing (`standing()` in `render.mjs`): green when every case matches, amber from 90%, orange
from 50% and red below. The figures beside each bar say the same in text. A result square is green or red; the rows
below the grid list the red ones. A case that matches or not as a whole, with no counts or note, shows a red square
where it differs and a full green bar where it matches. What matches in full is listed, in green, below the rest: a
group's page lists the cases that differ, worst share first, then the matching ones (and one row for those `passing`
does not name); a category's groups and the engine's categories keep their order, with the ones that match in full
moved last. Dark mode takes a softer green (`--good` in `page.css`), which also stands further from the red for
colorblind readers.

`build.mjs` also writes `summary.svg` and `summary-dark.svg`: this engine's bars as a picture for its README, in
GitHub's light and dark themes. The README embeds them in a `<picture>` whose dark `<source>` has
`media="(prefers-color-scheme: dark)"`, and links the picture to the page.
