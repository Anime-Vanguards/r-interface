import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { profileArgsForReplay, relocate } from "../../cli/profile-replay.mjs";

const cwd = path.resolve("original folder");
const copy = path.resolve("saved folder");
const row = root => JSON.stringify({
	cwd: root,
	args: ["--boot-pack", path.join(root, "pack"), "--snapshot", path.join(root, "scene"), cwd + "-other", "relative"],
}) + "\n[4547555876653554386,-31705739460130055]\n";
assert.equal(relocate(row(cwd), cwd, copy), row(copy));
assert.deepEqual(profileArgsForReplay(["replay", "p", "--time"]), ["replay", "p", "--time"]);
assert.throws(() => profileArgsForReplay(["replay", "p", "--app-root", "copy"]), /usage/);
assert.throws(() => profileArgsForReplay(["replay", "p", "--out", "out", "--app-root"]), /usage/);

const saved = process.env.R_INTERFACE_PROFILE_APP_ROOT;
try {
	process.env.R_INTERFACE_PROFILE_APP_ROOT = "0";
	const argv = ["replay", "p", "--app-root", "copy", "--out", "out", "--exe", "other"];
	assert.deepEqual(profileArgsForReplay(argv), argv);
} finally {
	if (saved === undefined) delete process.env.R_INTERFACE_PROFILE_APP_ROOT;
	else process.env.R_INTERFACE_PROFILE_APP_ROOT = saved;
}

test("relocation preserves the output baseline without --against", t => {
	const source = fs.mkdtempSync(path.join(os.tmpdir(), "profile-replay-"));
	t.after(() => fs.rmSync(source, { recursive: true, force: true }));
	fs.writeFileSync(path.join(source, "play-profile.json"), JSON.stringify({ cwd }));
	for (const name of ["segments", "inputs", "checkpoints", "shots"]) {
		fs.writeFileSync(path.join(source, name + ".jsonl"), "");
	}
	const replay = ["replay", source, "--out", path.join(source, "out")];
	const relocated = [...replay, "--app-root", source];
	const baseline = argv => {
		const file = path.join(profileArgsForReplay(argv)[1], "output.jsonl");
		return fs.existsSync(file) ? fs.readFileSync(file, "utf8").split("\n").filter(Boolean).map(JSON.parse) : [];
	};
	assert.deepEqual(baseline(relocated), []);
	const output = ["one", "two"].map(message => ({ kind: "print", message, time: 1, seg: 0 }));
	fs.writeFileSync(path.join(source, "output.jsonl"), output.map(line => JSON.stringify(line) + "\n").join(""));
	const original = baseline(replay);
	const staged = baseline(relocated);
	assert.equal(original.length, 2);
	assert.equal(staged.length, original.length);
	assert.deepEqual(staged, original);
});
