#!/usr/bin/env node
// Runs every published Studio recording of an interface scene (data/studio/recordings/, README.md here) in r-interface
// and writes what matched, for the parity page's "Studio recordings" category (tools/parity-page/collect.mjs):
//
//   node tools/studio-recordings/run.mjs --engine <r-interface> --out <records>/studio-recordings.json [--only <area/scene>,...]
//       [--pixels] [--keep <dir>]
//
// A value matches when it is exactly Studio's at float32 precision (Roblox's Vector2 and UDim2 hold float32). A scene
// with text is only run where its fonts are: a Studio install, or fonts.mjs's open fonts in R_INTERFACE_ROBLOX_CONTENT. Without
// any, every text measures 0 px wide, and a family that is missing is measured in another one, so on such a machine the
// scene is recorded as not checked, which the page counts as a miss. With --pixels, a pixel scene is also drawn at the recording's scale and its pixels compared: they match when no
// channel of any pixel differs from Studio's by more than 2/255.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inflateSync } from 'node:zlib';
import { CONTROL, CONTROL_FIXTURE, textDrawing } from './text-drawing.mjs';

export const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
export const PUBLISHED = join(ROOT, 'data', 'studio', 'recordings');
// Studio's pictures the public repository holds (data/studio/pictures.json); a scene's file names them with pixels.folder
export const PICTURES = join(ROOT, 'data', 'studio', 'pictures');
export const PIXEL_SLACK = 2;
const USAGE = 'usage: run.mjs --engine <r-interface> --out <studio-recordings.json> [--only <area/scene>,...] [--pixels] [--keep <dir>]';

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

// Whether r-interface finds Roblox's fonts here (text/fonts.rs discover_content_root, without the registry)
export function robloxFonts(env = process.env) {
	if (env.R_INTERFACE_ROBLOX_CONTENT && existsSync(join(env.R_INTERFACE_ROBLOX_CONTENT, 'fonts'))) return true;
	if (!env.LOCALAPPDATA) return false;
	const versions = join(env.LOCALAPPDATA, 'Roblox', 'Versions');
	if (!existsSync(versions)) return false;
	return readdirSync(versions).some((v) => existsSync(join(versions, v, 'RobloxStudioBeta.exe')) && existsSync(join(versions, v, 'content', 'fonts')));
}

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

function drawn(engine, entry, work, pixels) {
	const { data } = entry;
	const fixture = join(work, `${entry.scene}.luau`);
	writeFileSync(fixture, data.fixture);
	const project = join(work, 'project');
	mkdirSync(project, { recursive: true });
	const out = join(work, `out-${entry.area}-${entry.scene}`);
	const [w, h] = data.viewport;
	const size = pixels ? ['--scale', String(data.pixels.scale), '--background', '0,0,0'] : ['--no-png'];
	execFileSync(engine, ['render', '--fixture', fixture, '--dir', out, '--project', project, '--viewport', `${w}x${h}`, '--margin', '0', ...size, '--offline', '--time', '1'], { stdio: ['ignore', 'ignore', 'pipe'], timeout: 300_000, cwd: work, windowsHide: true });
	return { scene: JSON.parse(readFileSync(join(out, 'scene.json'), 'utf8')), png: join(out, 'render.png') };
}

function render(engine, entry, work, pixels) {
	const { data } = entry;
	const { scene, png } = drawn(engine, entry, work, pixels);
	const value = parseEnvelope((scene.diagnostics?.output ?? []).map((o) => o.message).join('\n'), data.run_id);
	return { rows: new Map(value.rows ?? []), png: pixels ? png : null, missing: missingFonts(scene.diagnostics) };
}

// The font families a render drew or measured in another font because this machine has no file for them, by name
export function missingFonts(diagnostics) {
	// (an empty list is written as {})
	const families = (Array.isArray(diagnostics?.fonts) ? diagnostics.fonts : []).map(({ key }) => /^rbxasset:\/\/fonts\/families\/(.+)\.json/.exec(key)?.[1] ?? key);
	return [...new Set(families)].sort();
}
const notHere = (missing) => `not checked: this machine has no ${missing.join(', ')} font, so its text would be measured in another one`;

// How this r-interface draws text: 'whole' or 'quarter', read from its own picture of the same label (text-drawing.mjs)
export function engineTextDrawing(engine, work) {
	const entry = { area: 'text', scene: 'drawing', data: { fixture: CONTROL_FIXTURE, viewport: CONTROL.viewport, pixels: { scale: CONTROL.scale } } };
	return textDrawing(decodePng(readFileSync(drawn(engine, entry, work, true).png)));
}

// Why a picture with text can't be scored: { refused } when Studio drew its text the other way than r-interface does (it is in no
// count), { note } when nobody knows (a miss), else null
export function textRefusal(data, ours) {
	if (!data.fonts) return null;
	const theirs = data.recorded.text_drawing;
	if (!theirs) return { note: "not checked: the recording doesn't say whether Studio drew its text on whole or quarter pixels, so it has to be recorded again" };
	if (!ours) return { note: 'not checked: how r-interface draws text could not be read here' };
	return theirs === ours ? null : { refused: `Studio drew this picture's text on ${theirs} pixels in that session, and r-interface draws ${ours} pixels: it has to be recorded again` };
}

// One scene's record: { values: { total, match, differ, extra } | { note }, pixels?: { total, match, worst } | { note } | { refused } }
export function runScene(engine, entry, { work, fonts, pixels, text = () => null }) {
	const { data } = entry;
	if (!data.recorded) return { note: data.why };
	if (data.fonts && !fonts) {
		const note = "not checked: this machine has no Roblox fonts, so every text would measure 0 px wide";
		return { values: { note }, ...(data.pixels ? { pixels: { note } } : {}) };
	}
	const record = {};
	try {
		const { rows, missing } = render(engine, entry, work, false);
		record.values = missing.length ? { note: notHere(missing) } : compareRows(data.rows, rows);
	} catch (error) {
		record.values = { note: `r-interface failed: ${String(error.message).split('\n')[0]}` };
	}
	if (data.pixels) {
		const capture = join(data.pixels.folder === 'pictures' ? PICTURES : PUBLISHED, entry.area, data.pixels.file);
		if (!pixels) record.pixels = { note: 'not checked: run without --pixels' };
		else if (!existsSync(capture)) record.pixels = { note: "not checked: Studio's capture is kept out of this copy of the repository" };
		else {
			try {
				const { png, missing } = render(engine, entry, work, true);
				const refusal = missing.length ? { note: notHere(missing) } : textRefusal(data, data.fonts ? text() : null);
				record.pixels = refusal ?? comparePixels(decodePng(readFileSync(capture)), decodePng(readFileSync(png)));
			} catch (error) {
				record.pixels = { note: `not drawn: ${String(error.message).split('\n')[0]}` };
			}
		}
	}
	return record;
}

async function main(argv) {
	const opts = {};
	for (let i = 0; i < argv.length; i++) {
		const flag = argv[i].replace(/^--/, '');
		if (flag === 'pixels') opts.pixels = true;
		else opts[flag] = argv[++i];
	}
	if (!opts.engine || !opts.out) throw new Error(USAGE);
	const only = opts.only ? new Set(opts.only.split(',')) : null;
	const work = opts.keep ? resolve(opts.keep) : mkdtempSync(join(tmpdir(), 'r-interface-studio-recordings-'));
	mkdirSync(work, { recursive: true });
	const fonts = robloxFonts();
	const scenes = {};
	let ours;
	const text = () => (ours === undefined ? (ours = engineTextDrawing(resolve(opts.engine), work)) : ours);
	try {
		for (const entry of loadPublished()) {
			const key = `${entry.area}/${entry.scene}`;
			if (only && !only.has(key)) continue;
			const record = runScene(resolve(opts.engine), entry, { work, fonts, pixels: Boolean(opts.pixels), text });
			scenes[key] = record;
			const v = record.values;
			const shown = record.note ?? (v.note ?? `${v.match}/${v.total} values`) + (record.pixels ? `, pixels ${record.pixels.refused ?? record.pixels.note ?? `${record.pixels.match}/${record.pixels.total} (worst ${record.pixels.worst}/255)`}` : '');
			console.log(`${key}: ${shown}`);
		}
	} finally {
		if (!opts.keep) rmSync(work, { recursive: true, force: true });
	}
	mkdirSync(dirname(resolve(opts.out)), { recursive: true });
	writeFileSync(opts.out, `${JSON.stringify({ schema: 1, fonts, scenes }, null, '\t')}\n`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
	main(process.argv.slice(2)).catch((error) => { console.error(error.message); process.exit(1); });
}
