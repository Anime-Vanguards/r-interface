// node --test tools/studio-recordings/test.mjs: the published Studio recordings (README.md here), how a run compares them
// and how the parity page counts them (tools/parity-page/collect.mjs studioCategory).
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { deflateSync } from 'node:zlib';
import { comparePixels, compareRows, crc32, decodePng, loadPublished, drawsWorld, missingFonts, missingStudioTexture, NOT_RUN, outputText, parseEnvelope, PLAY_FRAMES, playCommands, playedWorld, RENDER_SECONDS, renderSize, robloxFonts, ROOT, runScene, runScenes, runScenesApart, sameValue, textRefusal } from './run.mjs';
import { textDrawing } from './text-drawing.mjs';
import { faceOf, LIST, OPEN_MARKER, prepareFonts } from './fonts.mjs';
import { sceneCase, studioCases } from '../parity-page/check-installed.mjs';
import { olderCaptures, OLDER_CAPTURES, sceneReason, studioCategory } from '../parity-page/collect.mjs';
import { OUT_OF_DATE } from '../parity-page/installed.mjs';
import { validate, validateResults } from '../parity-page/render.mjs';

test('every published scene is well formed and carries the fixture it is compared with', () => {
	const published = loadPublished();
	assert.ok(published.length > 0, 'data/studio/recordings/ has scenes');
	for (const { area, scene, data } of published) {
		const at = `${area}/${scene}`;
		assert.equal(data.schema, 1, at);
		assert.ok(typeof data.question === 'string' && data.question, `${at}: a question`);
		assert.ok(data.fixture.includes(`"${data.run_id}"`), `${at}: the fixture prints with its run id`);
		assert.ok(Array.isArray(data.viewport) && data.viewport.length === 2, `${at}: a viewport`);
		if (!data.recorded) {
			assert.ok(sceneReason(data.why)?.reason, `${at}: says why it has no recording, in words the parity page knows`);
			assert.equal(data.rows, undefined, `${at}: no values without a recording`);
			continue;
		}
		// (one made with our own automation tool says so, and names the client it ran, never Studio)
		if (data.recorded.source) {
			assert.equal(data.recorded.source, `studio-automation ${data.recorded.folder}`, `${at}: names our own automation tool's recording`);
			assert.match(data.recorded.studio, /^Roblox \d+\.\d+\.\d+\.\d+ client$/, `${at}: names the client it was recorded on`);
		} else {
			assert.match(data.recorded.studio, /^Roblox Studio \d+\.\d+/, `${at}: names the Studio it was recorded in`);
		}
		assert.match(data.recorded.folder, new RegExp(`^${area}/${scene}/\\d{4}-\\d\\d-\\d\\d-`), `${at}: names its recording folder`);
		assert.ok(Array.isArray(data.rows) && data.rows.length > 0 && data.rows.every((r) => Array.isArray(r) && r.length === 2 && typeof r[0] === 'string'), `${at}: values as [key, value]`);
		assert.equal(new Set(data.rows.map((r) => r[0])).size, data.rows.length, `${at}: each key once`);
	}
});

test('a value scene renders at the device scale its header names, and at the default without one', () => {
	assert.deepEqual(renderSize({ viewport: [800, 600] }, false), ['--no-png']);
	assert.deepEqual(renderSize({ viewport: [800, 600], scale: 1 }, false), ['--scale', '1', '--no-png']);
	assert.deepEqual(renderSize({ viewport: [800, 600], pixels: { scale: 1.5 } }, true), ['--scale', '1.5', '--background', '0,0,0']);
	assert.deepEqual(renderSize({ viewport: [800, 600], scale: 1, pixels: { scale: 1 } }, true), ['--scale', '1', '--background', '0,0,0']);
	for (const { area, scene, data } of loadPublished()) {
		if (data.scale !== undefined) assert.ok(typeof data.scale === 'number' && data.scale > 0, `${area}/${scene}: a scale is a device scale`);
	}
});

test('a scene is read after a second, and again after longer when it printed nothing in that second', () => {
	assert.equal(RENDER_SECONDS[0], 1);
	assert.ok(RENDER_SECONDS.length === 2 && RENDER_SECONDS[1] > RENDER_SECONDS[0]);
	assert.equal(outputText({ output: {} }), '');
	assert.equal(outputText({}), '');
	assert.equal(outputText({ output: [{ message: 'a' }, { message: '@@H x 0/1' }] }), 'a\n@@H x 0/1');
});

test('a picture of the 3D world is drawn by a headless r-interface play, longer when the scene printed nothing in time', () => {
	assert.ok(drawsWorld({ area: 'ui-world' }) && !drawsWorld({ area: 'ui-draw' }));
	const data = { run_id: 'R', viewport: [1920, 1080], pixels: { scale: 1.5 }, fixture: 'return function(Target) print("built", Target) end' };
	const commands = playCommands(data, 300, 'x.png');
	assert.deepEqual(commands.map((c) => c.cmd), ['eval', 'step', 'screenshot', 'quit']);
	assert.ok(commands[0].side === 'client' && commands[0].source.includes(data.fixture));
	assert.deepEqual([commands[1].frames, commands[2].layer, commands[2].file], [300, 'world', 'x.png']);
	const work = mkdtempSync(join(tmpdir(), 'r-interface-played-world-'));
	try {
		const entry = { area: 'ui-world', scene: 'boards', data };
		// (an engine that answers with `replies[k]` on its k-th run)
		const engine = (replies) => {
			const runs = [];
			const run = (exe, argv, { input }) => { runs.push({ argv, input: input.trim().split('\n').map((line) => JSON.parse(line)) }); return replies[runs.length - 1]; };
			return { run, runs };
		};
		const result = '@@R-INTERFACE {"type":"step","output":{"lines":["@@H R 0/1 00000000 2"]}}\n';
		const late = engine(['@@R-INTERFACE {"type":"step"}\n', result]);
		const png = playedWorld('engine', entry, work, { run: late.run });
		assert.equal(late.runs.at(-1).input[2].file, png);
		assert.deepEqual(late.runs.map((r) => r.input[1].frames), PLAY_FRAMES);
		assert.deepEqual([late.runs[0].argv[0], ...late.runs[0].argv.slice(2, 7)], ['play', '--headless', '--viewport', '1920x1080', '--scale', '1.5']);
		assert.ok(late.runs[0].argv.includes('--offline'));
		const online = engine([result]);
		playedWorld('engine', entry, work, { run: online.run, online: true });
		assert.ok(online.runs.length === 1 && !online.runs[0].argv.includes('--offline'));
		assert.throws(() => playedWorld('engine', entry, work, { run: engine(['', '']).run }), /printed no result/);
		assert.throws(() => playedWorld('engine', entry, work, { run: engine(['@@R-INTERFACE {"type":"error","message":"no adapter"}\n']).run }), /no adapter/);
	} finally {
		rmSync(work, { recursive: true, force: true });
	}
});

test('values match exactly at float32 precision, in Studio\'s order', () => {
	assert.ok(sameValue([441.666687, 335], [441.66668701171875, 335]));
	assert.ok(!sameValue([441.666687, 335], [441.666656, 335]));
	assert.ok(sameValue('a', 'a') && !sameValue(true, 'true'));
	const r = compareRows([['a', 1], ['b', [1, 2]], ['c', 'x']], new Map([['a', 1], ['b', [1, 3]], ['d', 0]]));
	assert.deepEqual(r, { total: 3, match: 1, differ: [[1, [1, 3]], [2, null]], extra: ['d'] });
});

test('a result is read back piece by piece and checked', () => {
	const body = JSON.stringify({ rows: [['A.AbsoluteSize', [10, 20]]] });
	const half = Math.ceil(body.length / 2);
	const pieces = [body.slice(0, half), body.slice(half)];
	const lines = [`noise @@H R1 0/2 ${crc32(body)} ${Buffer.byteLength(body)}`, ...pieces.map((p, i) => `@@H R1 ${i + 1}/2 ${crc32(p)} ${p}`), '@@H R2 0/1 00000000 3'];
	assert.deepEqual(parseEnvelope(lines.join('\n'), 'R1'), JSON.parse(body));
	assert.throws(() => parseEnvelope(lines.join('\n').replace(pieces[1], pieces[1].replace('20', '21')), 'R1'), /damaged/);
	assert.throws(() => parseEnvelope(lines.slice(0, 2).join('\n'), 'R1'), /missing/);
	assert.throws(() => parseEnvelope('', 'R1'), /no result/);
});

function png(width, height, rgba) {
	const rows = [];
	for (let y = 0; y < height; y++) rows.push(Buffer.from([0]), Buffer.from(rgba.subarray(y * width * 4, (y + 1) * width * 4)));
	const chunk = (kind, body) => { const len = Buffer.alloc(4); len.writeUInt32BE(body.length); return Buffer.concat([len, Buffer.from(kind, 'latin1'), body, Buffer.alloc(4)]); };
	const head = Buffer.alloc(13);
	head.writeUInt32BE(width, 0); head.writeUInt32BE(height, 4); head[8] = 8; head[9] = 6;
	return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', head), chunk('IDAT', deflateSync(Buffer.concat(rows))), chunk('IEND', Buffer.alloc(0))]);
}

test('pixels match within 2/255 per channel, and a missing pixel is a miss', () => {
	const studio = decodePng(png(2, 1, Buffer.from([10, 10, 10, 255, 200, 0, 0, 255])));
	assert.deepEqual(comparePixels(studio, { width: 2, height: 1, data: Buffer.from([12, 8, 10, 255, 196, 0, 0, 255]) }), { total: 2, match: 1, worst: 4 });
	assert.deepEqual(comparePixels(studio, { width: 1, height: 1, data: Buffer.from([10, 10, 10, 255]) }), { total: 2, match: 1, worst: 255 });
});

test('the page counts a scene with no recording as not measured, in the total, and a scene\'s values as its results', () => {
	const fixture = 'print("PUB")';
	const base = { schema: 1, question: 'q', viewport: [10, 10], run_id: 'PUB', fixture };
	const published = [
		{ area: 'ui-layout', scene: 'one', file: 'data/studio/recordings/ui-layout/one.json', data: { ...base, recorded: { studio: 'Roblox Studio 0.751.1', folder: 'ui-layout/one/2026-12-16-x' }, rows: [['A', 1], ['B', 2]] } },
		{ area: 'ui-layout', scene: 'two', file: 'data/studio/recordings/ui-layout/two.json', data: { ...base, recorded: { studio: 'Roblox Studio 0.751.1', folder: 'ui-layout/two/2026-12-16-x' }, rows: [['A', 1]] } },
		{ area: 'ui-draw', scene: 'paint', file: 'data/studio/recordings/ui-draw/paint.json', data: { ...base, wants_pixels: true, recorded: null, why: 'not recorded in Studio yet' } },
		{ area: 'ui-text', scene: 'words', file: 'data/studio/recordings/ui-text/words.json', data: { ...base, recorded: { studio: 'Roblox Studio 0.751.1', folder: 'ui-text/words/2026-12-16-x' }, rows: [['T', 3]], pixels: { file: 'words.studio.png', scale: 1 } } },
	];
	const records = mkdtempSync(join(tmpdir(), 'r-interface-studio-collect-'));
	try {
		const scenes = {
			'ui-layout/one': { values: { total: 2, match: 1, differ: [[1, 3]], extra: [] } },
			'ui-layout/two': { values: { total: 1, match: 1, differ: [], extra: [] } },
			'ui-draw/paint': { note: 'not recorded in Studio yet' },
			'ui-text/words': { values: { notRun: NOT_RUN.noFonts }, pixels: { note: 'r-interface failed: it stopped' } },
		};
		writeFileSync(join(records, 'studio-recordings.json'), JSON.stringify({ schema: 1, scenes }));
		const { category, results } = studioCategory(records, { published });
		const byName = Object.fromEntries(category.groups.map((g) => [g.name, g]));
		assert.deepEqual(Object.keys(byName), ['Layout', 'Drawing', 'Text', 'Older text captures']);
		assert.equal(byName['Older text captures'].match, 0);
		assert.equal(byName['Older text captures'].total, OLDER_CAPTURES.length);
		assert.ok(byName['Older text captures'].notMeasured.every((f) => f.reason === 'old-source' && existsSync(join(ROOT, f.path))));
		assert.deepEqual([byName.Layout.total, byName.Layout.match], [2, 1]);
		assert.deepEqual(byName.Layout.failing, [{ name: 'one', match: 1, total: 2, unit: 'values', path: 'data/studio/recordings/ui-layout/one.json' }]);
		assert.deepEqual(byName.Layout.passing, [{ name: 'two', path: 'data/studio/recordings/ui-layout/two.json' }]);
		// (a scene with a picture and no recording is two cases: its values and its picture)
		assert.deepEqual([byName.Drawing.total, byName.Drawing.match, byName.Drawing.notMeasured.map((f) => [f.name, f.reason])], [2, 0, [['paint', 'no-recording'], ['paint (pixels)', 'no-recording']]]);
		assert.deepEqual([byName.Text.total, byName.Text.match, byName.Text.failing.length, byName.Text.notMeasured.map((f) => f.reason)], [2, 0, 1, ['needs-roblox']]);
		assert.deepEqual(results.Layout.one, { lines: ['A: 1', 'B: 2'], differ: [[1, 'B: 3']] });
		const data = { schema: 2, engine: 'r-interface', repo: 'o/r', commit: 'abc', version: '1', measured: '2026-12-16T00:00:00Z', categories: [category] };
		assert.deepEqual(validate(data), []);
		assert.deepEqual(validateResults(data, { schema: 2, engine: 'r-interface', commit: 'abc', categories: { studio: results } }), []);
		writeFileSync(join(records, 'studio-recordings.json'), JSON.stringify({ schema: 1, scenes: { 'ui-layout/one': scenes['ui-layout/one'] } }));
		assert.throws(() => studioCategory(records, { published }), /has no scene ui-layout\/two/);
		// (a recorded scene the run says nothing of was never compared)
		writeFileSync(join(records, 'studio-recordings.json'), JSON.stringify({ schema: 1, scenes: { ...scenes, 'ui-layout/two': {} } }));
		assert.throws(() => studioCategory(records, { published }), /has nothing for ui-layout\/two/);
	} finally {
		rmSync(records, { recursive: true, force: true });
	}
});

test('the open fonts come from one pinned revision, checked by SHA-256, with their licenses', async () => {
	const list = JSON.parse(readFileSync(LIST, 'utf8'));
	assert.match(list.revision, /^[0-9a-f]{40}$/);
	assert.deepEqual(list.families.map((f) => [f.family, f.license.id]), [['SourceSansPro', 'OFL-1.1'], ['Montserrat', 'OFL-1.1'], ['Arimo', 'Apache-2.0'], ['RobotoMono', 'Apache-2.0']]);
	assert.deepEqual(faceOf('SemiBoldItalic'), { weight: 600, style: 'italic' });
	assert.deepEqual(faceOf('Italic'), { weight: 400, style: 'italic' });
	assert.throws(() => faceOf('Wide'), /no weight/);
	const out = mkdtempSync(join(tmpdir(), 'r-interface-open-fonts-'));
	try {
		const sha256 = 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad'; // of "abc"
		const small = { repository: 'o/r', revision: 'R', families: [{ family: 'Fam', folder: 'ofl/fam', license: { id: 'OFL-1.1', file: 'OFL.txt', sha256 }, files: { 'static/Fam-Bold.ttf': sha256 } }] };
		const asked = [];
		const get = async (url) => { asked.push(url); return Buffer.from('abc'); };
		await prepareFonts(out, { list: small, get });
		assert.deepEqual(asked.sort(), ['https://raw.githubusercontent.com/o/r/R/ofl/fam/OFL.txt', 'https://raw.githubusercontent.com/o/r/R/ofl/fam/static/Fam-Bold.ttf']);
		assert.deepEqual(JSON.parse(readFileSync(join(out, 'fonts/families/Fam.json'), 'utf8')), { name: 'Fam', faces: [{ name: 'Bold', weight: 700, style: 'normal', assetId: 'rbxasset://fonts/Fam-Bold.ttf' }] });
		assert.ok(existsSync(join(out, 'fonts/Fam-Bold.ttf')) && existsSync(join(out, 'licenses/Fam-OFL.txt')));
		// (the folder says it holds open fonts, so a run there scores no scene with text)
		assert.deepEqual(JSON.parse(readFileSync(join(out, OPEN_MARKER), 'utf8')), { repository: 'o/r', revision: 'R', families: ['Fam'] });
		assert.equal(robloxFonts({ R_INTERFACE_ROBLOX_CONTENT: out }), 'open');
		await prepareFonts(out, { list: small, get });
		assert.equal(asked.length, 2, 'files already there are not downloaded again');
		rmSync(join(out, 'fonts/Fam-Bold.ttf'));
		await assert.rejects(prepareFonts(out, { list: small, get: async () => Buffer.from('abd') }), /not the file fonts.json names/);
	} finally {
		rmSync(out, { recursive: true, force: true });
	}
});

test('a family this machine lacks is named, so its scene is not checked', () => {
	assert.deepEqual(missingFonts({ fonts: [{ key: 'rbxasset://fonts/families/BuilderSans.json', message: 'm' }, { key: 'rbxasset://fonts/families/BuilderSans.json|700|normal', message: 'm' }] }), ['BuilderSans']);
	assert.deepEqual(missingFonts({ fonts: [] }), []);
	assert.deepEqual(missingFonts({ fonts: {} }), []);
	assert.deepEqual(missingFonts(undefined), []);
});

// a black picture with six letters of the given columns, two columns apart
function letters(list, height = 4) {
	const width = 2 + list.reduce((n, columns) => n + columns.length + 2, 0);
	const data = Buffer.alloc(width * height * 4);
	let x = 2;
	for (const columns of list) {
		for (const value of columns) {
			for (let y = 1; y < height; y++) data.fill(value, (y * width + x) * 4, (y * width + x) * 4 + 4);
			x++;
		}
		x += 2;
	}
	return { width, height, data };
}

test('a picture says whether its text sits on whole or quarter pixels', () => {
	const box = (image) => [0, 0, image.width, image.height];
	const whole = letters(Array(6).fill([90, 255, 90]));
	assert.equal(textDrawing(whole, box(whole)), 'whole');
	const quarter = letters([[90, 255, 90], [40, 255, 140], [90, 255, 90], [40, 255, 140], [90, 255, 90], [40, 255, 140]]);
	assert.equal(textDrawing(quarter, box(quarter)), 'quarter');
	const joined = letters(Array(5).fill([90, 255, 90]));
	assert.equal(textDrawing(joined, box(joined)), null);
});

test('a picture whose text was drawn the other way is refused, and one that does not say is not checked', () => {
	const text = (drawing) => ({ fonts: true, recorded: { text_drawing: drawing } });
	assert.equal(textRefusal(text('whole'), 'whole'), null);
	assert.match(textRefusal(text('quarter'), 'whole').refused, /quarter pixels in that session, and r-interface draws whole/);
	assert.match(textRefusal(text(undefined), 'whole').note, /^not checked/);
	assert.equal(textRefusal(text('whole'), null).notRun, NOT_RUN.drawing);
	assert.equal(textRefusal({ fonts: false, recorded: {} }, 'whole'), null);
	// (refused: not measured, in the total; its values still count)
	const records = mkdtempSync(join(tmpdir(), 'r-interface-studio-refused-'));
	try {
		const data = { schema: 1, question: 'q', viewport: [10, 10], run_id: 'PUB', fixture: 'print("PUB")', wants_pixels: true, recorded: { studio: 'Roblox Studio 0.751.1', folder: 'ui-text/words/2026-12-16-x', text_drawing: 'quarter' }, rows: [['T', 3]], pixels: { file: 'words.studio.png', scale: 1 } };
		const published = [{ area: 'ui-text', scene: 'words', file: 'data/studio/recordings/ui-text/words.json', data }];
		writeFileSync(join(records, 'studio-recordings.json'), JSON.stringify({ schema: 1, scenes: { 'ui-text/words': { values: { total: 1, match: 1, differ: [], extra: [] }, pixels: { refused: textRefusal(text('quarter'), 'whole').refused } } } }));
		const { category } = studioCategory(records, { published });
		const group = category.groups.find((g) => g.name === 'Text');
		assert.deepEqual([group.total, group.match, group.notMeasured.map((c) => [c.name, c.reason])], [2, 1, [['words (pixels)', 'recording-unclear']]]);
		assert.deepEqual(validate({ schema: 2, engine: 'r-interface', repo: 'o/r', commit: 'abc', version: '1', measured: '2026-12-16T00:00:00Z', categories: [category] }), []);
	} finally {
		rmSync(records, { recursive: true, force: true });
	}
});

test('the public repository holds exactly the Studio pictures data/studio/pictures.json approves, each listed for the export', () => {
	const root = new URL('../../', import.meta.url);
	const approved = JSON.parse(readFileSync(new URL('data/studio/pictures.json', root), 'utf8')).approved;
	// (the export's list lives in .oss/, which the export itself leaves out: in the public tree only the rest is checked)
	const exportFile = new URL('.oss/export.json', root);
	const binaries = existsSync(exportFile) ? new Set(JSON.parse(readFileSync(exportFile, 'utf8')).binaries) : null;
	const pictures = fileURLToPath(new URL('data/studio/pictures/', root));
	const held = existsSync(pictures) ? readdirSync(pictures).flatMap((area) => readdirSync(join(pictures, area)).map((f) => `${area}/${f.replace(/\.studio\.png$/, '')}`)) : [];
	assert.deepEqual([...held].sort(), [...approved].sort(), 'data/studio/pictures/ holds the approved pictures and nothing else');
	for (const name of approved) {
		if (binaries) assert.ok(binaries.has(`data/studio/pictures/${name}.studio.png`), `${name}: listed under binaries in .oss/export.json`);
		const [area, scene] = name.split('/');
		const published = loadPublished().find((p) => p.area === area && p.scene === scene);
		assert.equal(published?.data.pixels?.folder, 'pictures', `${name}: its scene's file finds it in data/studio/pictures/`);
	}
});

test('only a built-in base texture missing from the install calls for the installed picture', () => {
	const base = 'rbxasset://textures/ui/Scroll/scroll-top.png';
	const absent = (uri) => ({ [uri]: { error: `not in the local Studio install: ${uri}` } });
	assert.equal(missingStudioTexture(absent(base)), true);
	assert.equal(missingStudioTexture({ [base]: { src: 'top.png' }, ...absent(base.replace('.png', '@2x.png')) }), false);
	assert.equal(missingStudioTexture({ [base]: { error: 'invalid PNG' } }), false);
	assert.equal(missingStudioTexture(absent('rbxassetid://42')), false);
	assert.deepEqual(sceneReason(NOT_RUN.textures), { reason: 'needs-roblox' });
});

test('a scene this machine or copy cannot check is not run here, with what it lacks', () => {
	const content = mkdtempSync(join(tmpdir(), 'r-interface-studio-content-'));
	try {
		mkdirSync(join(content, 'fonts'));
		assert.equal(robloxFonts({ R_INTERFACE_ROBLOX_CONTENT: content }), 'studio');
		assert.equal(robloxFonts({}), false);
	} finally {
		rmSync(content, { recursive: true, force: true });
	}
	const data = { fixture: 'print("X")', run_id: 'X', viewport: [10, 10], fonts: true, recorded: { studio: 'Roblox Studio 0.751.1', folder: 'ui-text/none/2026-12-16-x', text_drawing: 'whole' }, rows: [['T', 3]], pixels: { file: 'none.studio.png', scale: 1 } };
	const entry = { area: 'ui-text', scene: 'none', data };
	// (open fonts or none: neither values nor picture are scored; a picture with no capture here says that first)
	assert.deepEqual(runScene('no-engine', entry, { fonts: 'open', pixels: true }), { values: { notRun: NOT_RUN.openFonts }, pixels: { notRun: NOT_RUN.capture } });
	assert.deepEqual(runScene('no-engine', entry, { fonts: false, pixels: false }), { values: { notRun: NOT_RUN.noFonts }, pixels: { notRun: NOT_RUN.noPixels } });
});

test('scenes run side by side give the records and lines of scenes run in a row', async () => {
	const nowhere = mkdtempSync(join(tmpdir(), 'r-interface-no-studio-'));
	try {
		// (without Roblox's fonts a scene with text is not run, so this needs no engine)
		const env = { ...process.env, LOCALAPPDATA: nowhere };
		delete env.R_INTERFACE_ROBLOX_CONTENT;
		const only = new Set(loadPublished().filter((e) => e.data.fonts && e.data.recorded).slice(0, 7).map((e) => `${e.area}/${e.scene}`));
		assert.equal(only.size, 7);
		const opts = { pixels: true, only, env }, row = [], apart = [];
		const one = runScenes('no-engine', { ...opts, log: (line) => row.push(line) });
		const several = await runScenesApart('no-engine', { ...opts, log: (line) => apart.push(line), jobs: 3 });
		assert.deepEqual(several, one);
		assert.deepEqual([Object.keys(several.scenes), apart], [Object.keys(one.scenes), row], 'in the published order');
		assert.deepEqual(await runScenesApart('no-engine', { ...opts, log: () => {}, jobs: 1 }), one);
	} finally {
		rmSync(nowhere, { recursive: true, force: true });
	}
});

test('a late scene is still said at its place, and a process that ends early fails the run', async () => {
	const dir = mkdtempSync(join(tmpdir(), 'r-interface-scenes-')), program = join(dir, 'scenes.mjs');
	try {
		// (every process's first scene takes longest)
		writeFileSync(program, `let done = 0;
process.on('message', (m) => {
	if (m.engine) return process.send({});
	if (process.env.ENDS_AT === m.key) process.exit(3);
	setTimeout(() => process.send({ key: m.key, record: { of: m.key }, line: m.key }), done++ ? 5 : 200);
});
`);
		const keys = loadPublished().slice(0, 12).map((e) => `${e.area}/${e.scene}`), only = new Set(keys), said = [];
		const run = await runScenesApart('no-engine', { only, program, jobs: 4, log: (line) => said.push(line) });
		assert.deepEqual([said, Object.keys(run.scenes)], [keys, keys]);
		assert.deepEqual(run.scenes[keys[5]], { of: keys[5] });
		await assert.rejects(runScenesApart('no-engine', { only, program, jobs: 4, log: () => {}, env: { ...process.env, ENDS_AT: keys[6] } }), new RegExp(`the process running ${keys[6]} ended with 3`));
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});

test("the maintainers' run keeps only a case's result and its counts, for the cases the public run can't score", () => {
	assert.deepEqual(sceneCase({ total: 4, match: 4, differ: [], extra: [] }, 'values'), { result: 'pass', numbers: { match: 4, total: 4, unit: 'values' } });
	assert.deepEqual(sceneCase({ total: 9, match: 7, worst: 30 }, 'pixels'), { result: 'fail', numbers: { match: 7, total: 9, unit: 'pixels' } });
	assert.deepEqual(sceneCase({ notRun: 'no Michroma font' }, 'values'), { result: 'not run', note: 'no Michroma font' });
	assert.deepEqual(sceneCase({ refused: 'drawn the other way' }, 'pixels'), { result: 'unscored', note: 'drawn the other way' });
	// (a failure's message names the PC's paths: only what failed is kept)
	assert.deepEqual(sceneCase({ note: 'r-interface failed: Command failed: C:\\x\\r-interface.exe' }, 'values'), { result: 'fail', note: 'r-interface failed' });
	assert.deepEqual(sceneCase({ note: 'not checked: the recording does not say' }, 'pixels'), { result: 'fail', note: 'not checked: the recording does not say' });
	const base = { recorded: { studio: 'Roblox Studio 0.751.1' }, rows: [['A', 1]] };
	const published = [
		{ area: 'ui-text', scene: 'words', data: { ...base, fonts: true, pixels: { file: 'w.png' } } },
		{ area: 'ui-text', scene: 'boxes', data: { ...base } },
		{ area: 'ui-text', scene: 'later', data: { why: 'not recorded yet' } },
		{ area: 'ui-draw', scene: 'paint', data: { ...base, pixels: { file: 'p.png' } } },
	];
	const run = { scenes: { 'ui-text/words': { values: { total: 1, match: 1, differ: [] }, pixels: { total: 4, match: 3, worst: 9 } }, 'ui-text/boxes': { values: { total: 1, match: 0, differ: [[0, 2]] } } } };
	// (a scene without text, the public run scores itself; one without a recording has nothing to score)
	assert.deepEqual(studioCases('ui-text', run, published), { words: { result: 'pass', numbers: { match: 1, total: 1, unit: 'values' } }, 'words (pixels)': { result: 'fail', numbers: { match: 3, total: 4, unit: 'pixels' } } });
	assert.throws(() => studioCases('ui-draw', run, published), /has no scene ui-draw\/paint/);
	// (nor one the repository does not publish)
	assert.deepEqual(studioCases('ui-text', run, published.map((p) => ({ ...p, file: p.scene })), (file) => file !== 'words'), {});
});

test('a missing texture uses the installed picture alone, without replacing values or a measured miss', () => {
	const records = mkdtempSync(join(tmpdir(), 'r-interface-textures-'));
	const data = { recorded: { studio: 'Roblox Studio 0.751.1' }, rows: [['Width', 10]], pixels: { file: 'bar.png' } };
	const published = [{ area: 'ui-layout', scene: 'bar', file: 'bar.json', data }];
	const installed = { groups: { 'studio-ui-layout': { cases: { 'bar (pixels)': { result: 'pass' } } } }, stale: [] };
	const layout = (pixels, answers) => {
		const values = { match: 0, total: 1, differ: [[0, 11]] };
		writeFileSync(join(records, 'studio-recordings.json'), JSON.stringify({ scenes: { 'ui-layout/bar': { values, pixels } } }));
		return studioCategory(records, { published, installed: answers }).category.groups[0];
	};
	try {
		const missing = { notRun: NOT_RUN.textures };
		const group = layout(missing, installed);
		assert.deepEqual([group.total, group.match, group.failing[0].name, group.passing[0].name], [2, 1, 'bar', 'bar (pixels)']);
		assert.equal(layout(missing, null).notMeasured[0].reason, 'needs-roblox');
		assert.equal(layout({ match: 8, total: 10 }, installed).failing.length, 2);
	} finally {
		rmSync(records, { recursive: true, force: true });
	}
});

test('the page counts a case the public run cannot check as our own PC found it while that is current, else as not measured', () => {
	const base = { schema: 1, question: 'q', viewport: [10, 10], run_id: 'PUB', fixture: 'print("PUB")', recorded: { studio: 'Roblox Studio 0.751.1', folder: 'ui-text/x/2026-12-16-x' }, rows: [['T', 3], ['U', 4]] };
	const published = ['a', 'b', 'c', 'd'].map((scene) => ({ area: 'ui-text', scene, file: `data/studio/recordings/ui-text/${scene}.json`, data: { ...base, fonts: true, pixels: { file: `${scene}.studio.png`, scale: 1 } } }));
	const records = mkdtempSync(join(tmpdir(), 'r-interface-studio-maintainers-'));
	try {
		const away = { values: { notRun: NOT_RUN.openFonts }, pixels: { notRun: NOT_RUN.capture } };
		writeFileSync(join(records, 'studio-recordings.json'), JSON.stringify({ schema: 1, fonts: 'open', scenes: { 'ui-text/a': away, 'ui-text/b': away, 'ui-text/c': away, 'ui-text/d': away } }));
		const run = { studio: '0.751.0.1', date: '2026-12-19', commit: 'f'.repeat(40) };
		const cases = {
			a: { result: 'pass', numbers: { match: 2, total: 2, unit: 'values' } },
			'a (pixels)': { result: 'fail', numbers: { match: 7, total: 9, unit: 'pixels' } },
			b: { result: 'not run', note: NOT_RUN.family(['Michroma']) },
			'b (pixels)': { result: 'unscored', note: textRefusal({ fonts: true, recorded: { text_drawing: 'quarter' } }, 'whole').refused },
			c: { result: 'fail', note: 'r-interface failed' },
			'c (pixels)': { result: 'fail', note: textRefusal({ fonts: true, recorded: {} }, 'whole').note },
		};
		const installed = { groups: { 'studio-ui-text': { ...run, pins: {}, sources: {}, cases } }, stale: [] };
		const { category } = studioCategory(records, { published, installed });
		const text = category.groups.find((g) => g.name === 'Text');
		assert.deepEqual([text.total, text.match], [8, 1]);
		assert.deepEqual(text.passing, [{ name: 'a', path: published[0].file, installed: run }]);
		assert.deepEqual(text.failing, [{ name: 'a (pixels)', match: 7, total: 9, unit: 'pixels', path: published[0].file, installed: run }, { name: 'c', note: 'r-interface failed', path: published[2].file, installed: run }]);
		assert.deepEqual(text.notMeasured.map((u) => [u.name, u.reason]), [['b', 'needs-font'], ['b (pixels)', 'recording-unclear'], ['c (pixels)', 'recording-incomplete'], ['d', 'needs-roblox'], ['d (pixels)', 'needs-roblox']]);
		assert.deepEqual(validate({ schema: 2, engine: 'r-interface', repo: 'o/r', commit: 'abc', version: '1', measured: '2026-12-16T00:00:00Z', categories: [category] }), []);
		// (nothing counts from a record that is out of date, and each case says so)
		const stale = studioCategory(records, { published, installed: { groups: {}, stale: [{ group: 'studio-ui-text', cases: Object.keys(cases), why: 'native/src changed' }] } }).category.groups.find((g) => g.name === 'Text');
		assert.deepEqual([stale.total, stale.match, stale.notMeasured.length], [8, 0, 8]);
		assert.deepEqual([stale.notMeasured[0].reason, stale.notMeasured[0].note], ['needs-roblox', OUT_OF_DATE]);
	} finally {
		rmSync(records, { recursive: true, force: true });
	}
});

test('an older text capture leaves its group once a published scene asks its question again, so the question counts once', () => {
	const published = [{ area: 'ui-text', scene: 'text-dotted-glyphs' }, { area: 'ui-text', scene: 'text-truncate-ellipsis' }, { area: 'ui-text', scene: 'tabs' }];
	const left = olderCaptures(published);
	assert.equal(left.length, OLDER_CAPTURES.length - 2);
	assert.ok(!left.some((f) => f.name === 'Dotted glyphs' || f.name === 'Truncation ellipsis'));
	assert.ok(left.every((f) => f.reason === 'old-source' && existsSync(join(ROOT, f.path))));
	assert.deepEqual(olderCaptures(OLDER_CAPTURES.map(([, , scene]) => ({ area: scene.split('/')[0], scene: scene.split('/')[1] }))), []);
});
