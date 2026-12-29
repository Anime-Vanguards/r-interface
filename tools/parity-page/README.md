# Parity page

A static site, published to GitHub Pages from main: which of this repository's cases match Roblox, one level per page. The first page
lists the categories, a category's page its groups, a group's page its cases, and a case with results has a page of them. r-engine,
r-object and r-interface each publish their own site; the tabs at the top of every page link to the other two.

Every case is in one of five states: Matches, Close, Differs, Not measured or Doesn't apply. [FORMAT.md](FORMAT.md) says what each means,
how they are counted, which reasons a case may give and what the data files hold. It is the same in all three repositories. This file
says how r-interface collects its cases.

## Files

- `collect.mjs`: this repository's part. It reads what CI's tests wrote and writes `parity.json` and the results of the cases that have
  them. The comment at its top says which tests, and what a case and a match are. The scene tools write free texts about what they
  could not compare; `SCENE_REASONS` there turns each into a reason of the shared list, and a text it doesn't know stops the collect.
- `members.mjs`: the documented members that the "Documented members" categories count. Each `data/docs/scope-<area>.json`
  names classes, members and enums; `members.mjs --docs <creator-docs checkout>` writes their documented members to
  `data/docs/members-<area>.json` (names only). A member matches only when a case taken from the documentation names it
  (its page, or its `covers`) or a recorded play session that names it (`covers` in `tools/play/probe-cases.json`) matches; a member
  no case names isn't measured ("No test case yet"). `--enum-cases input` writes
  `native/src/engine/input/docs/enums.luau`, a case per enum item of `scope-input.json` with the value the reference gives
  it; run it again after changing that scope's enums. Those cases score their own row only: a value check is a lookup,
  so an enum item counts as a documented member only once a behaviour case names it (`LOOKUP_RECORDS` in `collect.mjs`).
- `check-installed.mjs`, `installed.mjs`: the cases that need a Studio install, below.
- `states.mjs`, `render.mjs`, `build.mjs`, `installed.mjs`, `page.css`, `page.js`, `test.mjs`, `FORMAT.md`: the same files in all three
  repositories (r-engine has no `installed.mjs`). `shared.json` names their contents, and `test.mjs` fails when one changes alone.

The workflow (`.github/workflows/ci.yml`) runs the tests with a records folder set, then `collect.mjs` and
`build.mjs`, and keeps the site as the `parity-page` artifact. On a push to main the `pages` job publishes it. That
job checks out nothing and has only `pages: write` and `id-token: write`. A failed publish does not fail the run: it
leaves an error at the top of the run's page, and the live page stays as it was. The repository variable
`PARITY_PAGE=off` turns publishing off.

A push to main that changes this folder also starts `.github/workflows/parity-page.yml`, which rebuilds the site
from the `parity.json` and `results.json.gz` it already publishes and puts it live in a minute or two, without waiting
for the tests. When the published data has another format than the code reads, it leaves the page to CI.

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

A case named `<member> (default)` checks only the member's default value: it counts as a documented case but not as a case
for the member, whose behaviour it does not show.

## Cases that need a Studio install

The public run can't check every case. It lacks Roblox Studio's player scripts, which some documented cases and Play sessions run
with. It also lacks the samples used for sound levels and the textures used for default scroll bars. It lacks Studio's fonts: it downloads open copies of four families (`tools/studio-recordings/fonts.mjs`), and they measure some
text differently from Studio's own files, so it compares no scene with text. And it lacks most of Studio's pictures, which aren't
published.

A PC with Studio installed checks those cases, online and with a state folder of its own, so a font face counts only where that run
fetched it (`tools/studio-recordings/README.md`). The page calls it "our own PC":

```sh
node tools/parity-page/check-installed.mjs --studio <version>
```

runs the groups that have no current record (`--all`: every group; `--group <id>`: one) and writes `data/parity/installed.json`, which is
committed. `docs-<file>` groups are documented cases whose CI record says they did not run for lack of an install (`needs` and `not_run`);
`studio-<area>` groups are the interface scenes of an area that the public run can't compare (a scene's values where it has text, its
picture where it has one), run on this checkout's release build; the `play-studio` group is the Play scenarios and probes that use
Roblox's player scripts or sound samples from the install's content folder (`R_INTERFACE_ROBLOX_CONTENT`), played on that build. Each
group holds its cases' results (pass, fail, or why that PC could not compare it either) and their counts
(values, pixels or steps that match, of how many), r-interface's
commit, the r-engine and r-object pins, Studio's version, the date and a digest of each of its sources. Results and counts only: no values, captures,
pixels, fonts, font measures or lines read in a session. `--list` shows what is current. `installed.mjs` has the format.

- `collect.mjs` counts a case from that file only where the public run could not check it. A case that run checked keeps its result.
- A category's "How it's measured" says how many of its cases are from that PC, and the day.
- A case with no result there isn't measured ("Needs Roblox Studio"): it counts in the total and
  not as a match.
- A group is stale once the r-engine or r-object pin or one of its sources changes: its case file, the test helpers it shares, or a folder of the code its
  cases run through (for a `studio-<area>` group: the area's recordings, the tool that compares them and r-interface's code; for
  `play-studio`: the scenarios, probes and places, Studio's answers to them, the tool that plays them and r-interface's code). `GROUPS` in
  `check-installed.mjs` names them. A stale group's cases aren't measured until the command is run again, and
  `collect.mjs` prints which and why, so a record can't go stale silently.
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

Serve `site/` over HTTP to follow the links between levels: a folder's link opens its `index.html` there. Every page reads
without scripts; `page.js` only shows a tapped result square's line on a touch screen, which shows no titles.

`build.mjs` also writes `summary.svg` and `summary-dark.svg`, the first page's rows as a picture. The repository's README shows them in a
`<picture>` that links to the page.
