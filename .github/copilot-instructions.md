# Instructions for coding agents

This repository's agent guide is [AGENTS.md](../AGENTS.md): read it before you change anything. Its "Sources" section, repeated
here, holds for every change.

## Sources

These rules hold for every change to this repository: code, data, tests and docs, whoever or whatever writes it.
Read them before you write code.

A change may rest only on:
- Roblox's public documentation, API reference and DevForum posts.
- Open-source code under a license that fits GPL-2.0-or-later, with its notice kept.
- General literature (textbooks, papers, articles) that is not known to be patented by Roblox.
- What an unmodified Roblox Studio, run and signed in normally, does through its documented scripting and plugin APIs.
- Your own design.

A change may never rest on:
- Engine flags: reading or overriding them (FFlag, FInt and the like), FLog or DFLog channels, log files, or any log other than
  Studio's Output window.
- Reading, searching, dumping, disassembling or decompiling a Roblox program or its memory.
- Hooks, injected code, patched programs, or a simulator or harness that runs Studio or a Roblox client with any of them, and
  anything captured with one.
- Code, shaders, tables, fonts, textures or other data copied from a Roblox install or program.
- Roblox's Next Generation Physics Solver (its papers, patents and notes), a two-stage primal solver (a velocity or position
  solve, then a second stage that corrects constraint error from constraint Jacobians and Hessians), or the Augmented Vertex
  Block Descent method.
- The Roblox sign-in stored by Studio or a browser. Never read it, and add no new use of a Roblox cookie.

Not sure about a source? Treat it as not allowed, and ask in an issue before you use it.

Each commit names its source in one trailer line: `Source: docs <url>`, `Source: studio-public-api <capture file>`,
`Source: open-source <repo@rev, license>` or `Source: own` (your own design, speed work, refactor or tooling). A pull
request says the same in its description. A pull request that rests on anything in the second list is closed.
