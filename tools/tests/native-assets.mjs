// The CLI's side of assets, which the engine downloads (native/src/download.rs, whose own checks are
// `cargo test --release download::`): `r-interface assets` answers the CLI (offline here, so no request goes
// out) and reports the account and the Open Cloud API key without their secrets; child processes that
// download nothing get no credentials; cli/assets.mjs reads content ids as the engine does (pinned versions
// included) and lists Studio's installs as it does (under WSL, the Windows side's too). All credentials are synthetic,
// and the installs are stand-ins of empty files.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { pathToFileURL } from "node:url";
import { assetKey, assetKeyFromUri, assetKeyUri, isAssetKey, parseAssetUri, studioContentRoots, withoutCookie } from "../../cli/assets.mjs";
import { ensureEngine } from "../../cli/engine.mjs";

const directory = fs.mkdtempSync(path.join(os.tmpdir(), "r-interface-assets-test-"));
const cache = path.join(directory, "assets");
fs.mkdirSync(path.join(cache, "downloaded"), { recursive: true });
const png = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScLttAAAAABJRU5ErkJggg==", "base64");
fs.writeFileSync(path.join(cache, "123.png"), png);
// Version 2 of 123, pinned: its own file, other bytes
const pinnedPng = Buffer.concat([png, Buffer.from("v2")]);
fs.writeFileSync(path.join(cache, "123-v2.png"), pinnedPng);
fs.writeFileSync(path.join(cache, "thumb-AvatarHeadShot-42-150x150-webp.png"), png);
fs.writeFileSync(path.join(cache, "999.rbxmx"), "<roblox><url>rbxassetid://124</url></roblox>");
fs.writeFileSync(path.join(cache, "77.ttf"), Buffer.from([0, 1, 0, 0, 1, 2, 3]));
const local = path.join(directory, "local image.png");
fs.writeFileSync(local, png);
const SECRETS = ["dummy-native-assets", "dummy-broker-token", "dummy-env-cookie", "dummy-file-cookie", "dummy-env-api-key", "dummy-file-api-key"];
const noSecret = (text, what) => {
	for (const secret of SECRETS) assert.ok(!text.includes(secret), `${what} must not contain a credential`);
};

// The engine for `r-interface assets` (R_INTERFACE_BIN, as selftest sets it, else the current build)
const engine = await ensureEngine();

// `r-interface assets` with this environment only (no account variable or file of this machine's) over
// `repo`, a stand-in checkout whose .env a checkout build reads
const home = path.join(directory, "home");
const repo = path.join(directory, "checkout", "renderer");
fs.mkdirSync(home, { recursive: true });
fs.mkdirSync(repo, { recursive: true });
function assets(args, { env = {}, input = "" } = {}) {
	const clean = withoutCookie(process.env);
	for (const name of Object.keys(clean)) if (/^(?:ROBLOX_BROKER_|ROBLOX_ASSET_DELIVERY_USE_COOKIE$|R_INTERFACE_COOKIE_ENV$|R_INTERFACE_PROJECT$|R_INTERFACE_STATE_DIR$|R_INTERFACE_CACHE_DIR$|R_INTERFACE_STUDIO)/i.test(name)) delete clean[name];
	const result = spawnSync(engine, ["assets", ...args, "--repo", repo], {
		cwd: directory, encoding: "utf8", windowsHide: true, input, timeout: 60000,
		env: { ...clean, R_INTERFACE_STATE_DIR: directory, USERPROFILE: home, HOME: home, ROBLOX_BROKER_CREDENTIALS: path.join(directory, "absent.json"), R_INTERFACE_COOKIE_ENV: path.join(directory, "absent.env"), R_INTERFACE_PROJECT: path.join(directory, "no-project"), R_INTERFACE_STUDIO_IMAGES: "0", ...env },
	});
	assert.ok(result.status === 0 || result.status === 1, `r-interface assets ${args.join(" ")}: exit ${result.status} ${result.stderr}`);
	noSecret(result.stdout + result.stderr, "r-interface assets' output");
	return result;
}

try {
	// Content ids: the CLI's reader and the engine's (native/src/resolve.rs asset_ref, its cargo test) answer the
	// same table
	const table = JSON.parse(fs.readFileSync(new URL("../../native/tests/fixtures/content-ids.json", import.meta.url), "utf8"));
	const read = uri => {
		const asset = parseAssetUri(uri);
		return asset === null ? "not an asset id" : asset.error ? "loads nothing" : assetKey(asset);
	};
	for (const [uri, key] of table.assets) assert.equal(read(uri), key, JSON.stringify(uri));
	for (const uri of table.loadsNothing) assert.equal(read(uri), "loads nothing", JSON.stringify(uri));
	for (const uri of table.notAssetIds) assert.equal(read(uri), "not an asset id", JSON.stringify(uri));
	assert.deepEqual(parseAssetUri("rbxassetid://88&Version=+03&next=https://example.com/../x"), { id: "88", version: "3" });
	assert.equal(parseAssetUri("RBXASSETID://1").error, "a Roblox client loads nothing for this content id: its scheme is not in lower case");
	assert.deepEqual(["88", "88-v3"].map(assetKeyUri), ["rbxassetid://88", "rbxassetid://88&version=3"]);
	assert.deepEqual(["88", "88-v3"].map(key => assetKeyFromUri(assetKeyUri(key))), ["88", "88-v3"]);
	assert.deepEqual(["88", "88-v3", "88-v", "thumb-Asset-1-150x150-webp", "1234"].map(isAssetKey), [true, true, false, false, true]);

	// The account r-interface reports: which, never its value
	const allowed = { ROBLOX_ASSET_DELIVERY_USE_COOKIE: "1" };
	assert.deepEqual(JSON.parse(assets(["account", "--json"], { env: { ROBLOX_ASSET_DELIVERY_COOKIE: "dummy-env-cookie" } }).stdout), { access: null, apiKey: false, cookieSetting: false }, "a cookie is not used without ROBLOX_ASSET_DELIVERY_USE_COOKIE=1");
	const access = env => JSON.parse(assets(["account", "--json"], { env: { ...allowed, ...env } }).stdout).access;
	assert.equal(access({}), null);
	assert.equal(access({ ROBLOX_ASSET_DELIVERY_COOKIE: "dummy-env-cookie" }), "cookie");
	fs.writeFileSync(path.join(repo, ".env"), "ROBLOSECURITY=dummy-file-cookie\n");
	assert.equal(access({}), "cookie", "a checkout build reads its checkout's .env");
	fs.rmSync(path.join(repo, ".env"));
	const broker = { ROBLOX_BROKER_URL: "https://broker.example", ROBLOX_BROKER_TOKEN: "dummy-broker-token" };
	assert.equal(access({ ...broker, ROBLOX_ASSET_DELIVERY_COOKIE: "dummy-env-cookie" }), "broker", "a broker comes before the cookie");
	assert.equal(access({ ...broker, ROBLOX_BROKER_URL: "http://broker.example", ROBLOX_ASSET_DELIVERY_COOKIE: "dummy-env-cookie" }), null, "a refused broker address does not fall back to the cookie");
	assert.equal(assets(["account"], { env: broker }).stdout.trim(), "none", "nor is a broker, which holds one");
	assert.equal(assets(["account"], { env: { ...allowed, ...broker } }).stdout.trim(), "broker");

	// The Open Cloud API key: from its variable or the R_INTERFACE_COOKIE_ENV file, asked before the account, and
	// reported without its value; one that can't be a key is not used
	const reply = env => JSON.parse(assets(["account", "--json"], { env: { ...allowed, ...env } }).stdout);
	const account = env => {
		const { access, apiKey } = reply(env);
		return { access, apiKey };
	};
	const API_KEY = "ROBLOX_ASSET_DELIVERY_API_KEY";
	assert.deepEqual(account({}), { access: null, apiKey: false });
	assert.deepEqual(account({ [API_KEY]: "dummy-env-api-key" }), { access: null, apiKey: true });
	const cookieFile = path.join(directory, "cookie.env");
	fs.writeFileSync(cookieFile, ["ROBLOX_ASSET_DELIVERY_COOKIE=dummy-file-cookie", `${API_KEY}="dummy-file-api-key" # the key`, ""].join("\n"));
	assert.deepEqual(account({ R_INTERFACE_COOKIE_ENV: cookieFile }), { access: "cookie", apiKey: true }, "the key beside the cookie in R_INTERFACE_COOKIE_ENV's file");
	assert.equal(assets(["account"], { env: { R_INTERFACE_COOKIE_ENV: cookieFile } }).stdout.trim(), "api key");
	assert.equal(assets(["account"], { env: { ...allowed, R_INTERFACE_COOKIE_ENV: cookieFile } }).stdout.trim(), "api key, then cookie");
	assert.equal(assets(["account"], { env: { [API_KEY]: "dummy-env-api-key" } }).stdout.trim(), "api key");
	assert.deepEqual(account({ [API_KEY]: "dummy env api key" }), { access: null, apiKey: false }, "a key with spaces is not used");
	assert.deepEqual(account({ ...broker, [API_KEY]: "dummy-env-api-key" }), { access: "broker", apiKey: true });

	// The retired switch for Roblox Studio's account does nothing
	assert.deepEqual(reply({ R_OBJECT_STUDIO_COOKIE: "1" }), { access: null, apiKey: false, cookieSetting: true });
	for (const value of ["0", "true", "yes"]) assert.equal(reply({ ROBLOX_ASSET_DELIVERY_USE_COOKIE: value, ROBLOSECURITY: "dummy-env-cookie" }).access, null, value);
	fs.rmSync(cookieFile);

	// Offline resolution, as a render does it: the cache, thumbnails, local files, decals; no request
	const uris = ["rbxassetid://123", "rbxassetid://404", pathToFileURL(local).href, "rbxthumb://type=AvatarHeadShot&id=42&w=150&h=150", "rbxassetid://999"];
	const fetched = assets(["fetch", "--offline", "--json", "--stdin", uris[0]], { env: broker, input: uris.slice(1).join("\n") });
	assert.equal(fetched.status, 1, "some did not resolve");
	const rows = new Map(JSON.parse(fetched.stdout).map(({ uri, ...row }) => [uri, row]));
	assert.deepEqual([...rows.keys()], uris);
	const cached = rows.get("rbxassetid://123");
	assert.deepEqual([path.basename(cached.file), cached.kind, cached.mime, fs.readFileSync(cached.file).equals(png)], ["123.png", "image", "image/png", true]);
	assert.match(rows.get("rbxassetid://404").error, /offline and not cached/);
	assert.equal(path.resolve(rows.get(uris[2]).file), path.resolve(local));
	assert.equal(path.basename(rows.get(uris[3]).file), "thumb-AvatarHeadShot-42-150x150-webp.png", "cached thumbnails work offline");
	assert.match(rows.get("rbxassetid://999").error, /offline/, "nested decal images preserve offline mode");
	const fonts = assets(["fetch", "--offline", "--fonts", "--json", "77", "78"]);
	assert.deepEqual(JSON.parse(fonts.stdout).map(row => row.kind ?? "error"), ["font", "error"]);
	assert.ok(fs.readFileSync(path.join(cache, "fonts.json"), "utf8").includes("77.ttf"), "a cached font is listed in fonts.json");
	assert.match(assets(["fetch", "--offline", "rbxassetid://123"]).stdout, /^rbxassetid:\/\/123\t.*123\.png\r?\n$/);
	// A pinned version is its own file; a spelling a Roblox client loads nothing for says so
	const versions = ["rbxassetid://123&version=2", "rbxassetid://123&Version=02&x=y", "rbxassetid://123&version=0", "rbxassetid://123&version=3", "rbxassetid://123?version=2", "RBXASSETID://123"];
	const pinned = new Map(JSON.parse(assets(["fetch", "--offline", "--json", ...versions]).stdout).map(({ uri, ...row }) => [uri, row]));
	assert.deepEqual(versions.map(uri => (pinned.get(uri).file ? path.basename(pinned.get(uri).file) : pinned.get(uri).error)), [
		"123-v2.png",
		"123-v2.png",
		"123.png",
		"offline and not cached",
		"a Roblox client loads nothing for this content id: a ? follows its id",
		"a Roblox client loads nothing for this content id: its scheme is not in lower case",
	]);
	assert.ok(fs.readFileSync(pinned.get(versions[0]).file).equals(pinnedPng));

	// Child processes that download nothing get neither the cookie, the token nor the API key
	assert.deepEqual(withoutCookie({ ROBLOX_BROKER_TOKEN: "a", Roblox_Broker_Token: "b", ROBLOSECURITY: "c", ROBLOX_ASSET_DELIVERY_API_KEY: "d", roblox_asset_delivery_api_key: "e", ROBLOX_BROKER_URL: "https://env.example", PATH: "kept" }), { ROBLOX_BROKER_URL: "https://env.example", PATH: "kept" });
	// Studio's installs, newest first: on Linux under WSL (a kernel release naming Microsoft) the Windows side's too, across
	// its users; plain Linux never looks there. An install holds RobloxStudioBeta.exe.
	const users = path.join(directory, "Users");
	const versionsOf = user => path.join(users, user, "AppData", "Local", "Roblox", "Versions");
	const fakeInstall = (dir, seconds, studio = true) => {
		fs.mkdirSync(path.join(dir, "content"), { recursive: true });
		if (studio) fs.writeFileSync(path.join(dir, "RobloxStudioBeta.exe"), "");
		fs.utimesSync(dir, seconds, seconds);
	};
	fakeInstall(path.join(versionsOf("alice"), "version-old"), 1_000_000_000);
	fakeInstall(path.join(versionsOf("alice"), "version-new"), 1_000_000_020);
	fakeInstall(path.join(versionsOf("bob"), "version-middle"), 1_000_000_010);
	fakeInstall(path.join(versionsOf("alice"), "version-player"), 1_000_000_030, false);
	fs.mkdirSync(path.join(users, "Public"), { recursive: true });
	const machine = kernelRelease => ({ content: null, local: null, kernelRelease, windowsUsers: users });
	const wslInstalls = [path.join(versionsOf("alice"), "version-new"), path.join(versionsOf("bob"), "version-middle"), path.join(versionsOf("alice"), "version-old")];
	assert.deepEqual(studioContentRoots(machine("5.15.167.4-microsoft-standard-WSL2\n")), wslInstalls);
	assert.deepEqual(studioContentRoots(machine("4.4.0-19041-Microsoft\n")), wslInstalls);
	assert.deepEqual(studioContentRoots(machine("6.8.0-1021-azure\n")), []);
	assert.deepEqual(studioContentRoots(machine(null)), []);
	// R_INTERFACE_ROBLOX_CONTENT's folder first, then %LOCALAPPDATA%'s installs, then the Windows side's
	const localAppData = path.join(directory, "local");
	fakeInstall(path.join(localAppData, "Roblox", "Versions", "version-windows"), 1_000_000_001);
	assert.deepEqual(studioContentRoots({ ...machine("5.15.167.4-microsoft-standard-WSL2"), content: path.join(directory, "copy", "content"), local: localAppData }),
		[path.join(directory, "copy"), path.join(localAppData, "Roblox", "Versions", "version-windows"), ...wslInstalls]);
	console.log("Native assets: content ids read alike in the CLI and the engine; r-interface assets reports the account and the API key without them and resolves offline (cache, pinned versions, thumbnails, files, decals, fonts) without a request; child environments carry no credential; Studio's installs are listed as the engine lists them, under WSL the Windows side's.");
} finally {
	assert.equal(path.dirname(path.resolve(directory)), path.resolve(os.tmpdir()));
	assert.ok(path.basename(directory).startsWith("r-interface-assets-test-"));
	fs.rmSync(directory, { recursive: true, force: true });
}
