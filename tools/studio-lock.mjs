// Runs a command while holding the Studio lock, e.g.
//   node tools/studio-lock.mjs node tools/studio-mcp.cjs luau tools/studio/probe.luau
// Use it for anything that mounts GUI in Studio or captures its viewport outside `r-interface compare`.

import { spawn } from "node:child_process";
import { withStudioLock } from "../cli/lock.mjs";

const given = process.argv.slice(2);
// (a `--` before the command ends this tool's own options; one after it is the command's)
const [command, ...args] = given[0] === "--" ? given.slice(1) : given;
if (!command) {
	process.stderr.write("usage: node tools/studio-lock.mjs <command> [args...]\n");
	process.exit(2);
}
const status = await withStudioLock(`${command} ${args.join(" ")}`.slice(0, 200), async () => {
	// (not spawnSync: the lock's holder has to go on saying that it lives while the command runs, cli/lock.mjs)
	const child = spawn(command, args, { stdio: "inherit", shell: process.platform === "win32" });
	return new Promise(resolve => {
		child.once("error", () => resolve(1));
		child.once("close", code => resolve(code ?? 1));
	});
});
process.exit(status);
