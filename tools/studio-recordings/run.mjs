#!/usr/bin/env node
// Runs every published Studio recording of an interface scene (data/studio/recordings/, README.md here) in r-interface
// and writes what matched, for the parity page's "Studio recordings" category (tools/parity-page/collect.mjs):
//
//   node tools/studio-recordings/run.mjs --engine <r-interface> --out <records>/studio-recordings.json [--only <area/scene>,...]
//       [--pixels] [--keep <dir>]
//
// A value matches when it is exactly Studio's at float32 precision (Roblox's Vector2 and UDim2 hold float32). A scene
// with text is only scored where Studio's own fonts are (a Studio install, or its content folder in R_INTERFACE_ROBLOX_CONTENT).
// fonts.mjs's open fonts are other files (the open Source Sans Pro measures some strings differently), and without any font every
// text measures 0 px wide; a family that is missing is measured in another one. On such a machine the scene is recorded as not
// run here (`notRun`, with the reason), which the page counts as neither a match nor a miss, and so is a picture whose Studio
// capture this copy of the repository does not hold. With --pixels, a pixel scene is also drawn at the recording's scale and its
// pixels compared: they match when no channel of any pixel differs from Studio's by more than 2/255. A picture of the 3D world
// (the ui-world scenes: BillboardGuis and SurfaceGuis on parts) is drawn by a headless `r-interface play`, as `render` draws none of it.
import { execFileSync, fork } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { availableParallelism, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inflateSync } from 'node:zlib';
import { CONTROL, CONTROL_FIXTURE, textDrawing } from './text-drawing.mjs';
import { OPEN_MARKER } from './fonts.mjs';

export const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
export const PUBLISHED = join(ROOT, 'data', 'studio', 'recordings');
// Studio's pictures the public repository holds (data/studio/pictures.json); a scene's file names them with pixels.folder
export const PICTURES = join(ROOT, 'data', 'studio', 'pictures');
export const PIXEL_SLACK = 2;
const USAGE = 'usage: run.mjs --engine <r-interface> --out <studio-recordings.json> [--only <area/scene>,...] [--pixels] [--online] [--keep <dir>]';

// Every published scene, in a fixed order: { area, scene, file, data }
export function loadPublished(dir = PUBLISHED) {
	if (!existsSync(dir)) return [];
	const out = [];
	for (const area of readdirSync(dir, { withFileTypes: true }).filter((e) => e.isDirectory()).map((e) => e.name).sort()) {
		for (const name of readdirSync(join(dir, area)).filter((f) => f.endsWith('.json')).sort()) {
			const data = JSON.parse(readFileSync(join(dir, area, name), 'utf8'));
			if (data.area !== area || `${data.scene}.json` !== name) throw new Error(`studio-recordings: ${area}/${name} names ${data.area}/${data.scene}`);
			out.push({ area, scene: data.scene, file: `data/studio/recordings/${area}/${name}`, data });
		}
	}
	return out;
}

const f32 = (x) => (typeof x === 'number' ? Math.fround(x) : x);
export function sameValue(a, b) {
	if (Array.isArray(a) && Array.isArray(b)) return a.length === b.length && a.every((x, i) => sameValue(x, b[i]));
	if (typeof a === 'number' && typeof b === 'number') return f32(a) === f32(b);
	return JSON.stringify(a) === JSON.stringify(b);
}

// Studio's rows against r-interface's, in Studio's order: { total, match, differ: [[index, ours or null]] }. A row only
// r-interface has is a difference too, listed after Studio's.
export function compareRows(studioRows, ours) {
	const differ = [];
	const studioKeys = new Set();
	studioRows.forEach(([key, value], i) => {
		studioKeys.add(key);
		if (!ours.has(key)) differ.push([i, null]);
		else if (!sameValue(value, ours.get(key))) differ.push([i, ours.get(key)]);
	});
	const extra = [...ours.keys()].filter((key) => !studioKeys.has(key));
	return { total: studioRows.length, match: studioRows.length - differ.length, differ, extra };
}

const CRC_TABLE = (() => {
	const t = new Uint32Array(256);
	for (let i = 0; i < 256; i++) {
		let c = i;
		for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
		t[i] = c >>> 0;
	}
	return t;
})();
export function crc32(s) {
	let c = 0xffffffff;
	for (const b of Buffer.from(s, 'utf8')) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
	return ((c ^ 0xffffffff) >>> 0).toString(16).padStart(8, '0');
}

// The scene's measured values from r-interface's output: numbered lines "@@H <run> i/n <crc> <piece>" after a header
// "@@H <run> 0/n <crc> <length>", each piece and the whole body checked
export function parseEnvelope(text, runId) {
	const lines = String(text).split(/\r?\n/).map((l) => l.replace(/^.*?(@@H )/, '$1')).filter((l) => l.startsWith(`@@H ${runId} `));
	const head = lines.find((l) => l.startsWith(`@@H ${runId} 0/`));
	if (!head) throw new Error('the scene printed no result');
	const [, , frac, crc, len] = head.split(' ');
	const n = Number(frac.split('/')[1]);
	const pieces = [];
	for (let i = 1; i <= n; i++) {
		const line = lines.find((l) => l.startsWith(`@@H ${runId} ${i}/${n} `));
		if (!line) throw new Error(`piece ${i}/${n} of the result is missing`);
		const rest = line.slice(`@@H ${runId} ${i}/${n} `.length);
		if (crc32(rest.slice(9)) !== rest.slice(0, 8)) throw new Error(`piece ${i}/${n} of the result is damaged`);
		pieces.push(rest.slice(9));
	}
	const body = pieces.join('');
	if (Buffer.byteLength(body, 'utf8') !== Number(len) || crc32(body) !== crc) throw new Error('the result is damaged');
	return JSON.parse(body);
}

// Which fonts r-interface finds here (text/fonts.rs discover_content_root, without the registry): 'studio' for a Studio install's
// own, 'open' for fonts.mjs's open fonts (its folder holds OPEN_MARKER), false for none
export function robloxFonts(env = process.env) {
	const content = env.R_INTERFACE_ROBLOX_CONTENT;
	if (content && existsSync(join(content, 'fonts'))) return existsSync(join(content, OPEN_MARKER)) ? 'open' : 'studio';
	if (!env.LOCALAPPDATA) return false;
	const versions = join(env.LOCALAPPDATA, 'Roblox', 'Versions');
	if (!existsSync(versions)) return false;
	return readdirSync(versions).some((v) => existsSync(join(versions, v, 'RobloxStudioBeta.exe')) && existsSync(join(versions, v, 'content', 'fonts'))) && 'studio';
}

// Why a case is not run here (`{ notRun }`: neither a match nor a miss on the page), by what this machine or copy lacks
export const NOT_RUN = {
	noFonts: 'this machine has no Roblox fonts, so every text would measure 0 px wide',
	openFonts: "this machine has only the open copies of four of Studio's fonts (fonts.mjs), which measure some text differently from Studio's own",
	capture: "Studio's capture is kept out of this copy of the repository",
	noPixels: 'run without --pixels',
	textures: 'this machine lacks a built-in texture from Roblox Studio',
	family: (missing) => `this machine has no ${missing.join(', ')} font, so its text would be measured in another one`,
	drawing: 'how r-interface draws text could not be read here',
};

// A PNG (8-bit RGB or RGBA, not interlaced) as { width, height, data: RGBA }
export function decodePng(buf) {
	if (buf.readUInt32BE(0) !== 0x89504e47) throw new Error('not a PNG');
	let at = 8, width = 0, height = 0, type = 0;
	const idat = [];
	while (at < buf.length) {
		const len = buf.readUInt32BE(at);
		const kind = buf.toString('latin1', at + 4, at + 8);
		const body = buf.subarray(at + 8, at + 8 + len);
		if (kind === 'IHDR') {
			width = body.readUInt32BE(0); height = body.readUInt32BE(4); type = body[9];
			if (body[8] !== 8 || (type !== 2 && type !== 6) || body[12] !== 0) throw new Error('unsupported PNG');
		} else if (kind === 'IDAT') idat.push(body);
		else if (kind === 'IEND') break;
		at += 12 + len;
	}
	const bpp = type === 6 ? 4 : 3, stride = width * bpp, raw = inflateSync(Buffer.concat(idat));
	const data = Buffer.alloc(width * height * 4), prev = Buffer.alloc(stride), cur = Buffer.alloc(stride);
	for (let y = 0; y < height; y++) {
		const filter = raw[y * (stride + 1)];
		raw.copy(cur, 0, y * (stride + 1) + 1, (y + 1) * (stride + 1));
		for (let x = 0; x < stride; x++) {
			const a = x >= bpp ? cur[x - bpp] : 0, b = prev[x], c = x >= bpp ? prev[x - bpp] : 0;
			const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
			const add = [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][filter];
			cur[x] = (cur[x] + add) & 255;
		}
		for (let x = 0; x < width; x++) {
			for (let k = 0; k < 3; k++) data[(y * width + x) * 4 + k] = cur[x * bpp + k];
			data[(y * width + x) * 4 + 3] = bpp === 4 ? cur[x * bpp + 3] : 255;
		}
		cur.copy(prev);
	}
	return { width, height, data };
}

// Pixels within PIXEL_SLACK of Studio's, over Studio's picture: { total, match, worst }
export function comparePixels(studio, ours) {
	let match = 0, worst = 0;
	for (let y = 0; y < studio.height; y++) {
		for (let x = 0; x < studio.width; x++) {
			let apart = 255;
			if (x < ours.width && y < ours.height) {
				const s = (y * studio.width + x) * 4, o = (y * ours.width + x) * 4;
				apart = Math.max(...[0, 1, 2].map((k) => Math.abs(studio.data[s + k] - ours.data[o + k])));
			}
			if (apart <= PIXEL_SLACK) match++;
			worst = Math.max(worst, apart);
		}
	}
	return { total: studio.width * studio.height, match, worst };
}

// The size arguments a scene renders with: a pixel scene at its capture's scale, on black; a value scene at the device scale its
// header names (`scale`, copied into the published file: a scene recorded at another scale than the default 1.5, as
// ui-text/text-bounds-linegap-1x at 1), else at r-interface's default, with no picture
export function renderSize(data, pixels) {
	if (pixels) return ['--scale', String(data.pixels.scale), '--background', '0,0,0'];
	return [...(data.scale ? ['--scale', String(data.scale)] : []), '--no-png'];
}

// How long a scene runs before its result is read, in seconds of the engine's clock: one, and again for longer when it printed
// no result in that one (a scene that waits in its build while it measures, as ui-text/text-wrap-scaled-lineheight's frame a
// reading, or warms its fonts first). A scene that prints in time scores as it always has.
export const RENDER_SECONDS = [1, 60];

// What a render printed, line by line (r-interface writes an empty list as {})
export function outputText(diagnostics) {
	return (Array.isArray(diagnostics?.output) ? diagnostics.output : []).map((o) => o.message).join('\n');
}

// (every render of a run keeps its state, downloads included, in the run's own folder: a font face or asset counts only where this
// run has it, offline only what it was given, online what it fetched itself, never what a cache on this machine kept from before)
function drawn(engine, entry, work, pixels, { seconds = RENDER_SECONDS[0], online = false, env = process.env } = {}) {
	const { data } = entry;
	const fixture = join(work, `${entry.scene}.luau`);
	writeFileSync(fixture, data.fixture);
	const project = join(work, 'project');
	mkdirSync(project, { recursive: true });
	const out = join(work, `out-${entry.area}-${entry.scene}`);
	const [w, h] = data.viewport;
	const size = renderSize(data, pixels);
	const state = join(work, 'state');
	mkdirSync(state, { recursive: true });
	execFileSync(engine, ['render', '--fixture', fixture, '--dir', out, '--project', project, '--viewport', `${w}x${h}`, '--margin', '0', ...size, ...(online ? [] : ['--offline']), '--time', String(seconds)], { stdio: ['ignore', 'ignore', 'pipe'], timeout: 300_000, cwd: work, windowsHide: true,
		// the r-object inside this build draws the ViewportFrames, whatever r-object the machine has
		env: { R_INTERFACE_VIEWPORT_WORKER: resolve(engine), ...env, R_INTERFACE_STATE_DIR: state } });
	return { scene: JSON.parse(readFileSync(join(out, 'scene.json'), 'utf8')), png: join(out, 'render.png') };
}

function render(engine, entry, work, pixels, how = {}) {
	const { data } = entry;
	let drawing;
	for (const seconds of RENDER_SECONDS) {
		drawing = drawn(engine, entry, work, pixels, { ...how, seconds });
		if (outputText(drawing.scene.diagnostics).includes(`@@H ${data.run_id} 0/`)) break;
	}
	const { scene, png } = drawing;
	const value = parseEnvelope(outputText(scene.diagnostics), data.run_id);
	return { rows: new Map(value.rows ?? []), png: pixels ? png : null, missing: missingFonts(scene.diagnostics) };
}

// Whether a scene's picture is of the 3D world, which `render --fixture` draws nothing of
export const drawsWorld = ({ area }) => area === 'ui-world';

// How many frames, at 60 a second, such a scene plays before its picture is taken, and again when it printed no result in those
// (its character's spawn and its camera come first, and it prints 60 frames after it was built)
export const PLAY_FRAMES = [300, 3600];

// What a headless `r-interface play` is sent for a scene's picture: the scene on the client, as a client's script would build it, its
// frames, and the world alone as a picture (no top bar or player list over it)
export function playCommands(data, frames, png) {
	const source = `local fixture = (function()\n${data.fixture}\nend)()
local screen = Instance.new("ScreenGui")
screen.IgnoreGuiInset = true
local target = Instance.new("Frame")
target.Size = UDim2.fromScale(1, 1)
target.BackgroundTransparency = 1
target.Parent = screen
screen.Parent = game:GetService("Players").LocalPlayer:WaitForChild("PlayerGui")
fixture(target)`;
	return [
		{ cmd: 'eval', side: 'client', source },
		{ cmd: 'step', frames },
		{ cmd: 'screenshot', layer: 'world', file: png },
		{ cmd: 'quit' },
	];
}

const EMPTY_PLACE = '<roblox version="4"><Item class="Workspace" referent="W"><Properties><string name="Name">Workspace</string></Properties></Item></roblox>';

// The picture of a scene in the 3D world, as `r-interface play` draws it: the PNG's path
export function playedWorld(engine, entry, work, { online = false, env = process.env, run = execFileSync } = {}) {
	const { data } = entry;
	const out = join(work, `play-${entry.area}-${entry.scene}`);
	const state = join(work, 'state');
	for (const dir of [out, state]) mkdirSync(dir, { recursive: true });
	const place = join(out, 'place.rbxlx');
	writeFileSync(place, EMPTY_PLACE);
	const png = join(out, 'world.png');
	const [w, h] = data.viewport;
	for (const frames of PLAY_FRAMES) {
		// (a picture an earlier run left is never this run's)
		rmSync(png, { force: true });
		const input = playCommands(data, frames, png).map((command) => `${JSON.stringify(command)}\n`).join('');
		const stdout = String(run(engine, ['play', place, '--headless', '--viewport', `${w}x${h}`, '--scale', String(data.pixels.scale), '--out', out, ...(online ? [] : ['--offline'])],
			{ input, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024, stdio: ['pipe', 'pipe', 'pipe'], timeout: 300_000, cwd: work, windowsHide: true, env: { ...env, R_INTERFACE_STATE_DIR: state } }));
		const failed = stdout.split(/\r?\n/).filter((line) => line.startsWith('@@R-INTERFACE ')).map((line) => JSON.parse(line.slice('@@R-INTERFACE '.length))).find((reply) => reply.type === 'error' || reply.status === 'error');
		if (failed) throw new Error(`r-interface play: ${failed.message ?? failed.error ?? JSON.stringify(failed).slice(0, 200)}`);
		if (stdout.includes(`@@H ${data.run_id} 0/`)) return png;
	}
	throw new Error(`the scene printed no result in ${PLAY_FRAMES.at(-1)} frames of r-interface play`);
}

// The font families a render drew or measured in another font because this machine has no file for them, by name
export function missingFonts(diagnostics) {
	// (an empty list is written as {})
	const families = (Array.isArray(diagnostics?.fonts) ? diagnostics.fonts : []).map(({ key }) => /^rbxasset:\/\/fonts\/families\/(.+)\.json/.exec(key)?.[1] ?? key);
	return [...new Set(families)].sort();
}

// How this r-interface draws text: 'whole' or 'quarter', read from its own picture of the same label (text-drawing.mjs)
export function engineTextDrawing(engine, work, how) {
	const entry = { area: 'text', scene: 'drawing', data: { fixture: CONTROL_FIXTURE, viewport: CONTROL.viewport, pixels: { scale: CONTROL.scale } } };
	return textDrawing(decodePng(readFileSync(drawn(engine, entry, work, true, how).png)));
}

// Why a picture with text can't be scored: { refused } when Studio drew its text the other way than r-interface does (it is in no
// count), { note } when the recording doesn't say (a miss: it has to be recorded again), { notRun } when this machine can't tell
// how r-interface draws, else null
export function textRefusal(data, ours) {
	if (!data.fonts) return null;
	const theirs = data.recorded.text_drawing;
	if (!theirs) return { note: "not checked: the recording doesn't say whether Studio drew its text on whole or quarter pixels, so it has to be recorded again" };
	if (!ours) return { notRun: NOT_RUN.drawing };
	return theirs === ours ? null : { refused: `Studio drew this picture's text on ${theirs} pixels in that session, and r-interface draws ${ours} pixels: it has to be recorded again` };
}

// A missing optional high-resolution variant is normal. Require the renderer's explicit missing-install
// diagnostic for a base texture. Other asset or drawing errors must still count in the pixel comparison.
export function missingStudioTexture(images) {
	return Object.entries(images).some(([uri, image]) => uri.startsWith('rbxasset://textures/') && !uri.endsWith('@2x.png')
		&& image.error === `not in the local Studio install: ${uri}`);
}

// One scene's record: { values: { total, match, differ, extra } | { note } | { notRun }, pixels?: { total, match, worst } | { note } |
// { notRun } | { refused } }. `fonts` is robloxFonts()'s answer: a scene with text is scored only with Studio's own.
export function runScene(engine, entry, { work, fonts, pixels, text = () => null, online = false, env = process.env }) {
	const { data } = entry;
	if (!data.recorded) return { note: data.why };
	const capture = data.pixels ? join(data.pixels.folder === 'pictures' ? PICTURES : PUBLISHED, entry.area, data.pixels.file) : null;
	// (a picture this copy has no capture of can't be scored here whatever the fonts)
	const pictureHere = () => (!pixels ? { notRun: NOT_RUN.noPixels } : !existsSync(capture) ? { notRun: NOT_RUN.capture } : null);
	if (data.fonts && fonts !== 'studio') {
		const notRun = fonts === 'open' ? NOT_RUN.openFonts : NOT_RUN.noFonts;
		return { values: { notRun }, ...(data.pixels ? { pixels: pictureHere() ?? { notRun } } : {}) };
	}
	const record = {};
	let lacks = [];
	try {
		const { rows, missing } = render(engine, entry, work, false, { online, env });
		lacks = missing;
		record.values = missing.length ? { notRun: NOT_RUN.family(missing) } : compareRows(data.rows, rows);
	} catch (error) {
		record.values = { note: `r-interface failed: ${String(error.message).split('\n')[0]}` };
	}
	if (data.pixels) {
		const absent = pictureHere();
		if (absent) record.pixels = absent;
		else {
			try {
				const { png, missing } = drawsWorld(entry) ? { png: playedWorld(engine, entry, work, { online, env }), missing: lacks } : render(engine, entry, work, true, { online, env });
				const refusal = missing.length ? { notRun: NOT_RUN.family(missing) } : textRefusal(data, data.fonts ? text() : null);
				// Check the values here even when the picture needs Studio's built-in art. On the installed run
				// compare every pixel, including when a texture was expected but failed to load.
				const needsTexture = !drawsWorld(entry) && fonts !== 'studio'
					&& missingStudioTexture(JSON.parse(readFileSync(join(dirname(png), 'manifest.json'), 'utf8')).images);
				if (refusal) record.pixels = refusal;
				else if (needsTexture) record.pixels = { notRun: NOT_RUN.textures };
				else record.pixels = comparePixels(decodePng(readFileSync(capture)), decodePng(readFileSync(png)));
			} catch (error) {
				record.pixels = { note: `not drawn: ${String(error.message).split('\n')[0]}` };
			}
		}
	}
	return record;
}

// One scene's record and the line that says it, for scenes run one after another in <work>: what they share is looked up once
function sceneRunner(engine, { pixels, online, env, work }) {
	const fonts = robloxFonts(env), at = resolve(engine);
	let ours;
	const text = () => (ours === undefined ? (ours = engineTextDrawing(at, work, { online, env })) : ours);
	return {
		fonts,
		run(entry) {
			const record = runScene(at, entry, { work, fonts, pixels, text, online, env });
			const v = record.values;
			const said = (r) => r.refused ?? r.note ?? (r.notRun ? `not run here: ${r.notRun}` : null);
			const shown = record.note ?? (said(v) ?? `${v.match}/${v.total} values`) + (record.pixels ? `, pixels ${said(record.pixels) ?? `${record.pixels.match}/${record.pixels.total} (worst ${record.pixels.worst}/255)`}` : '');
			return { record, line: `${entry.area}/${entry.scene}: ${shown}` };
		},
	};
}

const sceneKey = (entry) => `${entry.area}/${entry.scene}`;

async function main(argv) {
	const opts = {};
	for (let i = 0; i < argv.length; i++) {
		const flag = argv[i].replace(/^--/, '');
		if (flag === 'pixels' || flag === 'online') opts[flag] = true;
		else opts[flag] = argv[++i];
	}
	if (!opts.engine || !opts.out) throw new Error(USAGE);
	const only = opts.only ? new Set(opts.only.split(',')) : null;
	const run = runScenes(opts.engine, { pixels: Boolean(opts.pixels), online: Boolean(opts.online), only, keep: opts.keep });
	mkdirSync(dirname(resolve(opts.out)), { recursive: true });
	writeFileSync(opts.out, `${JSON.stringify(run, null, '\t')}\n`);
}

// Every published scene (or those `only` names, as area/scene) run in `engine`: { schema: 1, fonts, scenes: { 'area/scene': record } }.
// Offline unless `online`, when r-interface fetches what a scene names (a font face Studio's family files list by asset id) itself.
// check-installed.mjs runs them online this way for the maintainers' run.
export function runScenes(engine, { pixels = false, online = false, only = null, keep = null, env = process.env, log = console.log } = {}) {
	const work = keep ? resolve(keep) : mkdtempSync(join(tmpdir(), 'r-interface-studio-recordings-'));
	mkdirSync(work, { recursive: true });
	const scenes = {};
	try {
		const runner = sceneRunner(engine, { pixels, online, env, work });
		for (const entry of loadPublished()) {
			if (only && !only.has(sceneKey(entry))) continue;
			const { record, line } = runner.run(entry);
			scenes[sceneKey(entry)] = record;
			log(line);
		}
		return { schema: 1, fonts: runner.fonts, scenes };
	} finally {
		if (!keep) rmSync(work, { recursive: true, force: true });
	}
}

// How many scenes runScenesApart runs at once: a scene is one or two runs of the engine, one processor's work most of the time
export const SCENE_JOBS = Math.max(1, Math.min(6, Math.floor(availableParallelism() / 4)));

// The same as runScenes, with the scenes shared out among <jobs> processes of this file: each takes the next one when it is done with
// one, and works in a folder of its own. The records and the lines come in the published order whichever is done first. The
// maintainers' run (check-installed.mjs) has 169 scenes, which took 4 to 9 minutes one after another.
export async function runScenesApart(engine, { pixels = false, online = false, only = null, env = process.env, log = console.log, jobs = SCENE_JOBS, program = fileURLToPath(import.meta.url) } = {}) {
	const keys = loadPublished().map(sceneKey).filter((key) => !only || only.has(key));
	if (jobs < 2 || keys.length < 2) return runScenes(engine, { pixels, online, only, env, log });
	const done = new Map();
	let next = 0, said = 0;
	const children = [];
	const work = () => new Promise((good, bad) => {
		const child = fork(program, ['--scenes'], { env, windowsHide: true, execArgv: [], stdio: ['ignore', 'inherit', 'inherit', 'ipc'] });
		children.push(child);
		let key = null;
		const more = () => {
			key = next < keys.length ? keys[next++] : null;
			if (key) child.send({ key });
			else child.disconnect();
		};
		child.on('message', (m) => {
			if (m.key) done.set(m.key, m);
			for (; done.has(keys[said]); said++) log(done.get(keys[said]).line);
			more();
		});
		child.on('error', bad);
		child.on('exit', (code, signal) => (key || code !== 0 ? bad(new Error(`studio-recordings: the process running ${key ?? 'scenes'} ended with ${signal ?? code}`)) : good()));
		child.send({ engine: resolve(engine), pixels, online });
	});
	try {
		await Promise.all(Array.from({ length: Math.min(jobs, keys.length) }, work));
	} finally {
		for (const child of children) if (child.exitCode === null && child.signalCode === null) child.kill();
	}
	return { schema: 1, fonts: robloxFonts(env), scenes: Object.fromEntries(keys.map((key) => [key, done.get(key).record])) };
}

// A process of runScenesApart's: told the engine first, then one scene after another, until its parent lets go of it
function sceneProcess() {
	const work = mkdtempSync(join(tmpdir(), 'r-interface-studio-recordings-'));
	const scenes = new Map(loadPublished().map((entry) => [sceneKey(entry), entry]));
	let runner = null;
	process.on('message', (m) => {
		if (m.engine) {
			runner = sceneRunner(m.engine, { pixels: m.pixels, online: m.online, env: process.env, work });
			process.send({});
		} else process.send({ key: m.key, ...runner.run(scenes.get(m.key)) });
	});
	process.on('exit', () => rmSync(work, { recursive: true, force: true }));
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
	if (process.argv[2] === '--scenes' && process.send) sceneProcess();
	else main(process.argv.slice(2)).catch((error) => { console.error(error.message); process.exit(1); });
}
