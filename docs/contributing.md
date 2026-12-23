# Reproducing a parity gap or measuring an optimization

Start with the [build instructions](../CONTRIBUTING.md#development-setup) and [allowed sources](../CONTRIBUTING.md#sources).
Run these commands from the repository root with a release build and Node.js 22.
The examples use `native/target/release/r-interface`. Append `.exe` to the executable path on Windows.

## Pick a case

In [r-interface deployments](https://github.com/Anime-Vanguards/r-interface/deployments), open the latest successful
`github-pages` deployment. On the [parity page](../tools/parity-page/README.md), follow a group down to a case.
Save its link, the result's revision and your local `git rev-parse HEAD`.
For a case that differs, reproduce the first difference. For one that isn't measured, the page says what is missing.
If the test skips locally, check its prerequisites.
Before starting a large change, [agree on the approach in an issue](../CONTRIBUTING.md#before-you-open-a-pr).

## Replay a UI case and a Play scenario

The [border-modes record](../data/studio/recordings/ui-draw/border-modes.json) gives the viewport,
fixture and Studio values for a scene with no text. For input or world behavior, find the scenario's `group/name`
in [scenarios.json](../tools/play/scenarios.json). These two checks use the local release binary.

```sh
node tools/studio-recordings/run.mjs --engine native/target/release/r-interface --only ui-draw/border-modes --out ../ui-values.json
node tools/play/run.mjs --engine native/target/release/r-interface --only Boot/joins --out ../ui-play.json
```

For the border scene, look under `values` for `match`, `total`, `differ` and `extra`.
This command checks values only. A matching layout can still draw the wrong pixels.
The [recordings guide](../tools/studio-recordings/README.md) explains missing pictures and font requirements.
For Play, compare `scenarios["Boot/joins"].lines` in your output with `lines` in the
[Studio take](../data/studio/play/boot/joins.json). A count of steps read only tells you the probes ran.
Use the [scenario's step tolerances](../tools/play/README.md#how-a-step-is-read). Save each run under a different name.

For a visual bug, follow the [Studio comparison guide](studio.md). Check [layout](layout.md) and text bounds
before pixels. Keep the viewport, device scale, fonts, assets and clock identical. Use `--reuse-only` on a compatible
local capture to compare both builds against one reference. Repeat with another size or scale to catch rounding errors.
If a [golden](testing.md) changes, show why with a Studio comparison
before proposing a new digest. Report font differences and cases you could not replay.

When a case spans repositories, include the dependency revisions from `native/Cargo.toml`.
The scripting and layout engine is [r-engine](https://github.com/Anime-Vanguards/r-engine),
and [r-object](https://github.com/Anime-Vanguards/r-object) draws the 3D world.

## Measure a change

Use [the CLI profiler](render.md#profiles---profile) to locate expensive work, then measure with profiling off.

The CI suite measures fast goldens on cold and warm state and stresses batched jobs. It works without the
full frozen story project used by `--suite full`. Check the [test prerequisites](testing.md#test-requirements-matrix),
including fonts. Verify the same scenarios and the same number of goldens ran in both builds.

Run the first measurement on the base commit. Rebuild with the change, then run the second measurement
on the same machine. Use fresh output names if you already have results. To select a different release binary,
add `--engine <path>` to both measurements with the corresponding path.

```sh
node tools/resources/measure.mjs --list
node tools/resources/measure.mjs --suite ci --repeat 3 --compare none --out ../r-interface-before.json
# Rebuild the changed revision here.
node tools/resources/measure.mjs --suite ci --repeat 3 --compare ../r-interface-before.json --out ../r-interface-after.json
```

Keep the inputs, worker count and cache conditions fixed. Report cold and warm runs separately.
The tool compares medians. For a speed claim, report elapsed times and their range from the JSON runs.
If the ranges overlap, alternate the two builds for more trials. Time and CPU are informational.
Check memory, bytes written and disk space retained for regressions as well.
Keep the [CI resource budgets](../AGENTS.md#resource-budgets) in force.

## What to put in the PR

- Link the case or workload. Give the two commits, commands, OS, hardware and settings so another person can repeat it.
- Show the smallest input, the expected result, both actual results and any remaining differences.
  For a speedup, give the viewport and device scale and show that the affected layouts and pixels still agree.
- For new Studio evidence, use a scene you made in unmodified Studio through documented APIs. Give the version,
  settings and repeat results. Follow the [source rules](../CONTRIBUTING.md#sources), including the `Source:` line
  on each commit and in the PR. Only share material you can redistribute.
- List the [checks you ran](../CONTRIBUTING.md#pull-request-guidelines) and explain any skips.
  For a behavior fix, include a regression test that fails on the base build.
  Keep generated runs out of the commit and explain any change to expected output with independent evidence.
