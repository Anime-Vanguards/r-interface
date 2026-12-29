#!/usr/bin/env node
// Plays the Play scenarios (tools/play/README.md) in r-interface play and writes what each step read, for the parity page's
// Play category (tools/parity-page/collect.mjs compares it with the client's captures):
//
//   node tools/play/run.mjs --engine <r-interface> --out <records>/play.json [--only <group/name>,...]
//       [--roblox-content <Studio's content folder>] [--r-object <r-object>] [--keep <dir>] [--online]
//
// Each scenario is an `r-interface play <place> --headless --session` of its own at 60 frames a second, offline unless
// --online. Frame 0 is the first frame after which Probe.ready() holds and the character stands at rest (firstFrame);
// then each frame's events go in with its step and each step's probe is read after its frame (the session's eval on
// the client), as a capture reads them on a client; both logs are marked read after
// frame 0's steps.
// A scenario that needs what this run lacks (Roblox's player scripts without --roblox-content, r-object's video without
// --r-object, a feature r-interface play does not have yet) gets a note, or its first step says what is missing.
//
// After the scenarios it plays every probe of studio-probes.luau that Studio has answered (probe-cases.mjs), each in a session
// of its own: the probe's setup on the server, then the probe on the client, whose one line is kept. --probes plays every
// probe that can run, recorded or not; --only takes a probe's <group>/<name> too.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inflateSync } from 'node:zlib';
import { PROBE_FRAMES, loadProbeCapture, loadProbes, probeId, probeNeedsStudio, probeText, setupText } from './probe-cases.mjs';
import { HERE, NEEDS, PLACES, ROOT, SAME_FRAME, captureFile, id, loadScenarios, rInterfaceEvent, stepLine } from './scenarios.mjs';

const USAGE = 'usage: run.mjs --engine <r-interface> --out <play.json> [--only <group/name>,...] [--roblox-content <dir>] [--r-object <r-object>] [--keep <dir>] [--online] [--probes]';
const READY_FRAMES = 1800;
const TIMEOUT_MS = 240_000;

// One r-interface play session: send(command) resolves with its reply, close() with whether it ended by itself
export function session(engine, argv, env) {
	const child = spawn(engine, ['play', ...argv], { cwd: ROOT, env, stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true });
	let buffer = '', stderr = '';
	const waiting = [];
	const exited = new Promise((done) => child.once('close', (code) => done(code)));
	child.on('error', (error) => { stderr += String(error.message); });
	// (a command written to a process that has just died: its exit, which fails the reply, says why)
	child.stdin.on('error', () => {});
	child.stderr.on('data', (chunk) => { stderr = (stderr + chunk).slice(-8000); });
	child.stdout.on('data', (chunk) => {
		buffer += chunk;
		let at;
		while ((at = buffer.indexOf('\n')) >= 0) {
			const line = buffer.slice(0, at).trim();
			buffer = buffer.slice(at + 1);
			if (!line.startsWith('@@R-INTERFACE ')) continue;
			let reply;
			try { reply = JSON.parse(line.slice('@@R-INTERFACE '.length)); } catch { continue; }
			waiting.shift()?.(reply);
		}
	});
	const next = () => new Promise((done, fail) => {
		const timer = setTimeout(() => fail(new Error('no reply in time')), TIMEOUT_MS);
		waiting.push((reply) => { clearTimeout(timer); done(reply); });
		exited.then((code) => { clearTimeout(timer); fail(new Error(`r-interface play exited (${code}): ${lastLine(stderr)}`)); });
	});
	return {
		ready: next(),
		send(command) {
			const reply = next();
			child.stdin.write(`${JSON.stringify(command)}\n`);
			return reply;
		},
		async close() {
			try { child.stdin.write('{"cmd":"quit"}\n'); child.stdin.end(); } catch { /* gone already */ }
			// (only ends one that hangs, and says so: a busy PC can take a while over the files it writes at the end)
			let hung = false;
			const timer = setTimeout(() => { hung = true; child.kill(); }, 300_000);
			await exited;
			clearTimeout(timer);
			if (hung) console.error('r-interface play did not end after quit');
			return !hung;
		},
	};
}

const lastLine = (text) => String(text).trim().split(/\r?\n/).filter(Boolean).at(-1)?.slice(0, 300) ?? '';

// Whether this r-interface has `play` at all: r-interface play answers `play --help` as "r-interface play: ...", a build before it with
// r-interface's own usage
export function hasPlay(engine) {
	const result = spawnSync(engine, ['play', '--help'], { cwd: ROOT, encoding: 'utf8', timeout: 60_000, windowsHide: true });
	return !result.error && /\br-interface play\b/.test(`${result.stdout}\n${result.stderr}`);
}

export async function evalClient(play, source) {
	const reply = await play.send({ cmd: 'eval', side: 'client', source });
	if (reply.type === 'error') throw new Error(reply.message);
	if (reply.status !== 'ok') return { error: reply.message ?? reply.status };
	return { value: reply.values?.[0] };
}

const short = (text) => String(text).replace(/\s+/g, ' ').slice(0, 240);

// Whether a scenario's session plays offline: unless --online, all but those that need Studio's player scripts
export const playsOffline = (s, opts) => !opts.online && s.needs !== 'studio';

// `r-object video`'s arguments for a frame step's clip: the recording at the moments play drew, with the network the session
// had (offline, r-object loads only the assets the live world could load, so the two draw the same world)
export function videoArgs(recording, times, viewport, video, offline) {
	return ['video', join(recording, 'scene.rbxm'), '--playback', join(recording, 'playback.json'), '--camera-track', join(recording, 'camera.json'),
		'--keep-default-camera', '--times', times.join(','), '--size', viewport, '--format', 'png', '--no-service', ...(offline ? ['--offline'] : []), '--out', video];
}

// Steps a session to frame 0: the first frame after which Probe.ready() holds and the character stands at rest
// (Probe.settled(): the client's frame 0 waits for its top bar, by when the character has long stood, where r-interface play
// has the bar from the start). `probe(call)` reads a probe on the client. Returns the frames it stepped, or the error
// that stopped it.
export async function firstFrame(game, probe) {
	for (let frames = 0; ; frames++) {
		const ready = await probe('Probe.ready() and Probe.settled()');
		if (ready.value === true) return { frames };
		if (frames >= READY_FRAMES) return { error: `never ready: ${ready.error ? short(ready.error) : 'no character at rest, log or controls'} after ${READY_FRAMES} frames` };
		await game.send({ cmd: 'step', frames: 1 });
	}
}

// Plays one scenario; returns its steps' lines (null for a step never reached) or { note } / { error } (check-installed.mjs plays
// those that need Roblox's player scripts in the maintainers' run)
export async function play(s, opts, probes) {
	if (s.needs === 'studio' && !opts.robloxContent) return { note: NEEDS.studio };
	if (s.needs === 'r-object' && !opts.rObject) return { note: NEEDS["r-object"] };
	const viewport = (s.viewport ?? [1920, 1080]).join('x');
	const out = mkdtempSync(join(opts.keep ?? tmpdir(), 'play-'));
	const argv = [PLACES[s.place ?? 'playground'], '--headless', '--session', '--fps', '60', '--viewport', viewport, '--out', out];
	if (s.clients > 1) argv.push('--client-profile', JSON.stringify(Array.from({ length: s.clients }, () => ({}))));
	// (the inputs its Roblox client had besides the device's own, as a touch screen on a PC, with its keyboard and mouse)
	if (s.inputs) argv.push('--client-profile', JSON.stringify({ device: { kind: s.device ?? 'desktop', inputs: s.inputs } }));
	else if (s.device === 'touch') argv.push('--device', 'touch');
	if (playsOffline(s, opts)) argv.push('--offline');
	const env = { ...process.env };
	if (opts.robloxContent) env.R_INTERFACE_ROBLOX_CONTENT = opts.robloxContent;
	const lines = s.steps.map(() => null);
	const game = session(opts.engine, argv, env);
	try {
		const ready = await game.ready;
		if (ready.type !== 'ready') return { error: short(ready.message ?? JSON.stringify(ready)) };
		const features = new Set(ready.features ?? []);
		if ((s.needs === 'sound' || s.needs === 'players') && !features.has(s.needs)) {
			lines[0] = stepLine(s.steps[0], NEEDS[s.needs]);
			return { lines };
		}
		const probe = async (call) => evalClient(game, `${probes}\nreturn ${call}`);
		const first = await firstFrame(game, probe);
		if (first.error) return { lines: [stepLine(s.steps[0], first.error), ...lines.slice(1)] };
		if (s.needs === 'r-object') await game.send({ cmd: 'record', action: 'start' });
		const shots = [];
		const read = async (frame) => {
			for (const [index, step] of s.steps.entries()) {
				if (step.f !== frame) continue;
				if (step.frame) {
					const file = join(out, `world-${frame}.png`);
					const shot = await game.send({ cmd: 'screenshot', layer: 'world', file });
					shots.push({ index, file, time: shot.time });
					continue;
				}
				const call = `Probe.${step.probe}(${(step.args ?? []).map((a) => JSON.stringify(a)).join(', ')})`;
				const result = await probe(call);
				lines[index] = stepLine(step, result.error ? `error ${short(result.error)}` : String(result.value));
			}
		};
		await read(0);
		// (what the boot logged is read: a step's log starts at frame 0, as in the capture's job)
		await probe('Probe.log("client"), Probe.log("server")');
		const deltas = recordedDeltas(s);
		if (deltas) {
			// (the frames the capture's play test stepped, each by its own delta: its frame number is the elapsed time in 1/60 s,
			// rounded, a frame's events go in with the step after the frame before theirs, and each step is read once its frame is
			// reached, as the capture's job did; past the recorded deltas, their mean. Each goes at the display's cadence, one
			// Heartbeat and one render step of that length as in the play test: without `display` the session gathers the deltas
			// into whole frames of 1/60 s)
			const mean = deltas.reduce((a, b) => a + b, 0) / deltas.length;
			let elapsed = 0, frame = 0, next = 0, k = 0;
			const events = [...(s.events ?? [])].sort((a, b) => a.f - b.f);
			while (frame < s.frames) {
				const now = [];
				while (next < events.length && events[next].f <= frame + 1) now.push(events[next++]);
				for (const e of now.filter((e) => e.act)) await probe(`Probe.act(${JSON.stringify(e.act)})`);
				const dt = k < deltas.length ? deltas[k++] : mean;
				const reply = await game.send({ cmd: 'step', frames: 1, dt, display: true, events: now.map(rInterfaceEvent).filter(Boolean) });
				if (reply.type === 'error') throw new Error(reply.message);
				elapsed += dt;
				const reached = Math.min(s.frames, Math.floor(elapsed * 60 + 0.5));
				for (let f = frame + 1; f <= reached; f++) await read(f);
				frame = Math.max(frame, reached);
			}
		} else {
			for (let frame = 1; frame <= s.frames; frame++) {
				const now = (s.events ?? []).filter((e) => e.f === frame);
				for (const e of now.filter((e) => e.act)) await probe(`Probe.act(${JSON.stringify(e.act)})`);
				const reply = await game.send({ cmd: 'step', frames: 1, events: now.map(rInterfaceEvent).filter(Boolean) });
				if (reply.type === 'error') throw new Error(reply.message);
				await read(frame);
			}
		}
		if (shots.length) await compareFrames(game, shots, s, lines, out, opts);
		return { lines };
	} catch (error) {
		const first = lines.findIndex((line) => line === null);
		if (first < 0) return { lines };
		lines[first] = stepLine(s.steps[first], `error ${short(error.message)}`);
		return { lines };
	} finally {
		await game.close();
		if (!opts.keep) rmSync(out, { recursive: true, force: true });
	}
}

// The frame deltas (s) a scenario's capture stepped, when it names them (frame_deltas: a Studio play test's own RenderStepped deltas
// from the scenario's frame 0), else null: such a scenario steps them, not a fixed 1/60 s
export function recordedDeltas(s, root = ROOT) {
	const file = join(root, captureFile(s));
	if (!existsSync(file)) return null;
	const deltas = JSON.parse(readFileSync(file, 'utf8')).frame_deltas;
	return Array.isArray(deltas) && deltas.length && deltas.every((d) => typeof d === 'number' && d > 0 && d < 1) ? deltas : null;
}

// The frame deltas a probe's recorded answer names (data/studio/play/probes.json frame_deltas), else null
export function recordedProbeDeltas(p) {
	const deltas = loadProbeCapture()?.probes?.[probeId(p)]?.frame_deltas;
	return Array.isArray(deltas) && deltas.length && deltas.every((d) => typeof d === 'number' && d > 0 && d < 1) ? deltas : null;
}

// Plays one probe; returns { line } or { note } / { error }
export async function playProbe(p, opts, probes) {
	if (probeNeedsStudio(p) && !opts.robloxContent) return { note: NEEDS.studio };
	const out = mkdtempSync(join(opts.keep ?? tmpdir(), 'probe-'));
	const argv = [PLACES[p.place], '--headless', '--session', '--fps', '60', '--viewport', (p.viewport ?? [1920, 1080]).join('x'), '--out', out];
	if (p.clients > 1) argv.push('--client-profile', JSON.stringify(Array.from({ length: p.clients }, () => ({}))));
	if (p.settings) argv.push('--client-profile', JSON.stringify({ settings: p.settings }));
	if (p.device === 'touch') argv.push('--device', 'touch');
	if (!opts.online && p.place !== 'roblox-scripts') argv.push('--offline');
	const env = { ...process.env };
	if (opts.robloxContent) env.R_INTERFACE_ROBLOX_CONTENT = opts.robloxContent;
	const game = session(opts.engine, argv, env);
	try {
		const ready = await game.ready;
		if (ready.type !== 'ready') return { error: short(ready.message ?? JSON.stringify(ready)) };
		if (p.character !== false) {
			const first = await firstFrame(game, async (call) => evalClient(game, `${probes}\nreturn ${call}`));
			if (first.error) return { error: first.error };
		}
		const setup = setupText(p);
		if (setup) {
			const made = await game.send({ cmd: 'eval', side: 'server', source: setup });
			if (made.status !== 'ok') return { error: `its setup: ${short(made.message ?? made.status)}` };
			await game.send({ cmd: 'step', frames: 2 });
		}
		let result = await game.send({ cmd: 'eval', side: 'client', source: probeText(p, 'return __Run()') });
		const waiting = result.id;
		// (a probe whose answer names the frame deltas its play test stepped from the body's first line steps those, one a step, then
		// their mean, each at the display's cadence as a scenario's are; else ten frames of 1/60 s a step)
		const deltas = recordedProbeDeltas(p);
		const mean = deltas ? deltas.reduce((a, b) => a + b, 0) / deltas.length : 0;
		// (a probe's events from outside it: each goes in with the step to its frame, counted in 1/60 s from here)
		const events = [...(p.events ?? [])];
		let elapsed = 0;
		for (let frames = 0, k = 0; result.status === 'yielded'; frames += deltas || p.events ? 1 : 10) {
			if (frames >= (deltas ? PROBE_FRAMES * 4 : PROBE_FRAMES)) return { error: `no line after ${frames} frames` };
			const dt = deltas ? (k < deltas.length ? deltas[k++] : mean) : 1 / 60;
			elapsed += dt;
			const due = [];
			while (events.length && events[0].f <= elapsed * 60 + 1e-6) due.push(rInterfaceEvent(events.shift()));
			const reply = await game.send(deltas ? { cmd: 'step', frames: 1, dt, display: true, events: due } : p.events ? { cmd: 'step', frames: 1, events: due } : { cmd: 'step', frames: 10 });
			if (reply.type === 'error') return { error: short(reply.message) };
			result = (reply.evals ?? []).find((e) => e.id === waiting) ?? result;
		}
		return result.status === 'ok' ? { line: String(result.values?.[0]) } : { error: short(result.message ?? result.status) };
	} catch (error) {
		return { error: short(error.message) };
	} finally {
		await game.close();
		if (!opts.keep) rmSync(out, { recursive: true, force: true });
	}
}

// A frame step: the world r-interface play drew at that frame against `r-object video`'s frame of the run's recording at that moment
async function compareFrames(game, shots, s, lines, out, opts) {
	const recording = join(out, 'recording');
	await game.send({ cmd: 'record', action: 'stop', out: recording });
	const viewport = (s.viewport ?? [1920, 1080]).join('x');
	const video = join(out, 'video');
	mkdirSync(video, { recursive: true });
	const result = spawnSync(opts.rObject, videoArgs(recording, shots.map((shot) => shot.time), viewport, video, playsOffline(s, opts)),
		{ env: { ...process.env, R_OBJECT_NO_GUIS: 'screen' }, encoding: 'utf8', timeout: 600_000, windowsHide: true });
	const frames = result.status === 0 ? listPngs(join(video, 'frames')) : [];
	for (const [k, shot] of shots.entries()) {
		const step = s.steps[shot.index];
		if (!frames[k]) { lines[shot.index] = stepLine(step, `r-object video drew no frame: ${short(lastLine(result.stderr || result.stdout))}`); continue; }
		const differ = differingPixels(shot.file, frames[k]);
		lines[shot.index] = stepLine(step, differ === 0 ? SAME_FRAME : `${differ} pixels differ from r-object video's`);
	}
}

const listPngs = (dir) => readdirSync(dir).filter((f) => f.endsWith('.png')).sort().map((f) => join(dir, f));

// Pixels whose colour differs between two PNGs (a size apart: all of them)
function differingPixels(a, b) {
	const read = (file) => decodePng(readFileSync(file));
	const [x, y] = [read(a), read(b)];
	if (x.width !== y.width || x.height !== y.height) return x.width * x.height;
	let differ = 0;
	for (let i = 0; i < x.data.length; i += 4) if (x.data[i] !== y.data[i] || x.data[i + 1] !== y.data[i + 1] || x.data[i + 2] !== y.data[i + 2]) differ++;
	return differ;
}

// A minimal PNG decoder for 8-bit RGB/RGBA, non-interlaced (what r-interface and r-object write)
function decodePng(bytes) {
	let at = 8, width = 0, height = 0, type = 0;
	const parts = [];
	while (at < bytes.length) {
		const length = bytes.readUInt32BE(at);
		const kind = bytes.toString('ascii', at + 4, at + 8);
		const body = bytes.subarray(at + 8, at + 8 + length);
		if (kind === 'IHDR') { width = body.readUInt32BE(0); height = body.readUInt32BE(4); type = body[9]; }
		else if (kind === 'IDAT') parts.push(body);
		at += 12 + length;
	}
	const channels = type === 6 ? 4 : 3;
	const raw = inflateSync(Buffer.concat(parts));
	const stride = width * channels;
	const out = Buffer.alloc(width * height * 4);
	let prev = Buffer.alloc(stride);
	for (let row = 0; row < height; row++) {
		const filter = raw[row * (stride + 1)];
		const line = Buffer.from(raw.subarray(row * (stride + 1) + 1, (row + 1) * (stride + 1)));
		for (let i = 0; i < stride; i++) {
			const left = i >= channels ? line[i - channels] : 0, up = prev[i], corner = i >= channels ? prev[i - channels] : 0;
			const p = left + up - corner, pa = Math.abs(p - left), pb = Math.abs(p - up), pc = Math.abs(p - corner);
			const predict = [0, left, up, (left + up) >> 1, pa <= pb && pa <= pc ? left : pb <= pc ? up : corner][filter];
			line[i] = (line[i] + predict) & 255;
		}
		for (let x = 0; x < width; x++) {
			for (let c = 0; c < 3; c++) out[(row * width + x) * 4 + c] = line[x * channels + c];
			out[(row * width + x) * 4 + 3] = channels === 4 ? line[x * channels + 3] : 255;
		}
		prev = line;
	}
	return { width, height, data: out };
}

async function main(argv) {
	const opts = {};
	for (let i = 0; i < argv.length; i++) {
		const key = argv[i].replace(/^--/, '');
		if (key === 'online' || key === 'probes') { opts[key] = true; continue; }
		if (!['engine', 'out', 'only', 'roblox-content', 'r-object', 'keep'].includes(key) || argv[i + 1] === undefined) throw new Error(`${USAGE} (bad argument ${argv[i]})`);
		opts[key.replace(/-(\w)/g, (_, c) => c.toUpperCase())] = argv[++i];
	}
	if (!opts.engine || !opts.out) throw new Error(USAGE);
	opts.engine = resolve(opts.engine);
	if (!existsSync(opts.engine)) throw new Error(`run: no ${opts.engine}`);
	if (opts.keep) mkdirSync(opts.keep, { recursive: true });
	const file = loadScenarios();
	const probes = readFileSync(join(HERE, 'probes.luau'), 'utf8');
	// (a probe's name may hold a comma)
	const only = opts.only ? { has: (name) => `,${opts.only},`.includes(`,${name},`) } : null;
	const record = { schema: 1, scenarios: {}, probes: {} };
	const built = hasPlay(opts.engine);
	for (const s of file.scenarios) {
		if (only && !only.has(id(s))) continue;
		const started = Date.now();
		const result = built ? await play(s, opts, probes) : { error: 'r-interface play is not built' };
		record.scenarios[id(s)] = result;
		const shown = result.note ?? result.error ?? `${result.lines.filter((l) => l !== null).length} / ${s.steps.length} steps read`;
		console.log(`${id(s)}: ${shown} (${((Date.now() - started) / 1000).toFixed(1)} s)`);
	}
	const recorded = loadProbeCapture()?.probes ?? {};
	for (const p of loadProbes()) {
		if (only ? !only.has(probeId(p)) : p.left || !(opts.probes || recorded[probeId(p)])) continue;
		const started = Date.now();
		const result = built ? await playProbe(p, opts, probes) : { error: 'r-interface play is not built' };
		record.probes[probeId(p)] = result;
		console.log(`${probeId(p)}: ${result.line ?? result.note ?? `error ${result.error}`} (${((Date.now() - started) / 1000).toFixed(1)} s)`);
	}
	mkdirSync(join(opts.out, '..'), { recursive: true });
	writeFileSync(opts.out, `${JSON.stringify(record, null, '\t')}\n`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
	main(process.argv.slice(2)).catch((error) => { console.error(error.message); process.exit(1); });
}
