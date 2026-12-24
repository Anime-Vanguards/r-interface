# Parity page format

r-engine, r-object and r-interface each publish a parity page. The three read and count the same way: this file, `states.mjs`,
`render.mjs`, `build.mjs`, `installed.mjs` (not in r-engine), `page.css`, `page.js` and `test.mjs` are the same in the three
repositories. `README.md` here says
how this repository collects its cases.

A change to a shared file is made in all three: raise the version in `shared.json`, put the file's new digest in it (the failing
test prints it) and copy the shared files over. The test also compares this repository with the other two where they are checked
out beside it.

## The states

| State | Meaning | In the total |
| --- | --- | --- |
| Matches | The same as Roblox | yes |
| Close | Not exact, but hard to tell from Roblox by eye | yes, and not as a match |
| Differs | Not the same as Roblox | yes |
| Not measured | No accepted Roblox recording to compare with yet, or no test case | yes, and not as a match |
| Doesn't apply | Something this tool can't show by its nature, such as networking for a renderer | no |

A total is always what matches, plus what is close, plus what differs, plus what isn't measured. The share is what matches, of
that total. So calling a case "Close" or "Not measured" never raises a share, and every page shows how many of its cases aren't
measured. The first page's total counts a case once, though two categories may list it (the same file and name, up to the folder in
front of the name).

A close case is one of its group's `failing` cases with `"close": true`. The collector that sets it does so by one rule for all of a
category's cases, and the category's "How it's measured" states the rule. Only a site with close cases shows the state.

"Doesn't apply" does take a case out of the total, so each of its reasons belongs to one tool, and that tool's collector checks
which cases may give it.

## Reasons

Every case that isn't measured or doesn't apply has a reason from the list in `states.mjs`. A collector names it by its key, and
the pages show its words. A key that isn't in the list stops the collector and the build. A longer explanation can follow as
the case's `note`, where it helps a reader; the pages fold it away.

A new reason is a change to `states.mjs` in all three repositories. It is four plain words at most, for someone who uses the library
and has never seen the tools here, and it says what is missing.

A test or a comment in the source names a reason in brackets: `not measured (no-recording)`, or
`not measured (not-recordable): <explanation>`.

A page's own sentences (names, "How it's measured") use the words of these states and no others, and describe how things are
now. The build refuses the words older pages used, such as "unscored" or "queued".

## parity.json (schema 2)

```json
{
	"schema": 2,
	"engine": "r-engine",
	"repo": "<owner>/<repo>",
	"commit": "<sha>",
	"version": "0.19.0",
	"measured": "2026-12-03T12:00:00Z",
	"categories": [{
		"id": "physics",
		"name": "Physics",
		"match": "One plain sentence: what the matching cases are.",
		"how": ["How it is measured, a paragraph each."],
		"groups": [{
			"name": "drop",
			"title": "Falling parts",
			"total": 4,
			"match": 1,
			"passing": [{ "name": "ball", "path": "tools/physics/scenarios/drop/ball.luau" }],
			"failing": [{ "name": "cube", "path": "tools/physics/scenarios/drop/cube.luau", "match": 12, "total": 130, "unit": "frames" }],
			"notMeasured": [
				{ "name": "wedge", "reason": "no-recording" },
				{ "name": "cone", "reason": "recording-incomplete", "note": "It ends before the cone comes to rest." }
			],
			"notApplicable": [{ "name": "hinge", "reason": "networking" }]
		}]
	}]
}
```

- `version`, `how`, `title`, `passing`, `notMeasured` and `notApplicable` may be left out.
- A group's `name` is its folder on the site, and links and other files point at it. `title`, when given, is what the page shows.
- `failing` holds the cases that differ, all of them. `total` is `match` plus the lengths of `failing` and `notMeasured`.
- `passing` may name fewer cases than `match`; the page counts the rest in one row.
- A case may have a `note`, a `path` and a `line` in the repository, and a `url` (a page of Roblox's documentation).
- A failing case made of several results gives `match` and `total`, in the `unit` it counts. The page draws them as a small bar.
- `"installed": { "studio": "...", "date": "...", "commit": "..." }` on a case that matches or differs says that it was checked on
  our own PC, which has Roblox Studio installed. The category's "How it's measured" says how many were.

`validate()` in `render.mjs` checks all of this, and `build.mjs` builds nothing from data that has a problem.

## Results (results.json)

```json
{
	"schema": 2,
	"engine": "r-engine",
	"commit": "<the same sha as parity.json's>",
	"categories": { "scripts": { "Client": { "animation_clips": {
		"lines": ["Roblox's first line", "..."],
		"differ": [[17, "r-engine's line in place of line 17"], [40, null, [{ "site": "r-object", "href": "rendering/fog/#bloom", "label": "r-object › Rendering › fog › bloom" }]]]
	} } } }
}
```

A case's `lines` are Roblox's, in order, and `differ` lists the ones the engine did not print, by index, each with the engine's
line printed in its place (`null` where it printed none). A third item names what causes the difference: cases on one of the three
sites, each linking to a folder of that `site` (a group's page, with `#<case>` for the case's row there, from `caseAnchors()` in
`render.mjs`). They must add up to the case's counts in `parity.json`, and a matching case has no `differ` entries; `build.mjs`
refuses results that do not (`validateResults()`), and publishes them gzipped as `results.json.gz`.

A case's results may also carry `frames`: pictures of what it compares (Roblox's, the engine's, their difference), each
`{ "src": "<group>/<case>.client.webp", "width": 320, "height": 180, "caption": "Roblox" }` with `src` a path inside a frames
folder. The case's page shows them after its lines at their own pixel size. `build.mjs --frames <dir>` names that folder and copies
into the site's `frames/` exactly the files the results show; it refuses results whose frames it cannot find there.

## The pages

One level per page: the engine's categories, a category's groups, a group's cases and a case's results. Each opens with its own row,
the engine's page with the site's total. A row has its bar, the share that matches and the number of cases in each state; a state
with none has an empty cell, and a list has no column for a state none of its rows has. In a bar, green matches, red differs and
grey isn't measured.

The pages show names, numbers and bars, and no sentences. What a reader may ask for is one step away: a category's `match`, `roblox`
and `how` are its "How it's measured" page, and a case's `note` is its title and, once for all that share it, under "Why".

Rows that match in full come after the others. A group's page lists the cases that differ, the worst share first, then the ones
not measured under their reasons, then the matching ones, and last, folded away, the ones that don't apply. A group with nothing
else has no row and no page. A case that differs as a whole, with
no counts, has a red square. Dark mode takes a softer green, which also stands further from the red for colorblind readers.

Every page reads without scripts. `page.js` only shows a tapped result square's line on a touch screen, which shows no titles.

`build.mjs` also writes `summary.svg` and `summary-dark.svg`, the first page's rows as a picture for a README, in GitHub's light and
dark themes.

## Build it

```sh
node tools/parity-page/build.mjs --data parity.json --out site/<repo> [--results results.json] [--frames <dir>]
node --test tools/parity-page/test.mjs
```

Serve `site/` over HTTP to follow the links between levels: a folder's link opens its `index.html` there.
