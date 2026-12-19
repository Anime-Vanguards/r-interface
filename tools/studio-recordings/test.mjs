// node --test tools/studio-recordings/test.mjs: the published Studio recordings (README.md here), how a run compares them
// and how the parity page counts them (tools/parity-page/collect.mjs studioCategory).
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { deflateSync } from 'node:zlib';
import { comparePixels, compareRows, crc32, decodePng, loadPublished, missingFonts, parseEnvelope, ROOT, sameValue, textRefusal } from './run.mjs';
import { textDrawing } from './text-drawing.mjs';
import { faceOf, LIST, prepareFonts } from './fonts.mjs';
import { studioCategory } from '../parity-page/collect.mjs';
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
			assert.ok(typeof data.why === 'string' && data.why, `${at}: says why it has no recording`);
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

test('the page counts unrecorded and unchecked scenes as misses, and a scene\'s values as its results', () => {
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
			'ui-text/words': { values: { note: 'not checked: no fonts' }, pixels: { note: 'not checked: no fonts' } },
		};
		writeFileSync(join(records, 'studio-recordings.json'), JSON.stringify({ schema: 1, scenes }));
		const { category, results } = studioCategory(records, { published });
		const byName = Object.fromEntries(category.groups.map((g) => [g.name, g]));
		assert.deepEqual(Object.keys(byName), ['Layout', 'Drawing', 'Text', 'Older text captures']);
		assert.equal(byName['Older text captures'].match, 0);
		assert.ok(byName['Older text captures'].failing.every((f) => /^not measured/.test(f.note) && existsSync(join(ROOT, f.path))));
		assert.deepEqual([byName.Layout.total, byName.Layout.match], [2, 1]);
		assert.deepEqual(byName.Layout.failing, [{ name: 'one', match: 1, total: 2, unit: 'values', path: 'data/studio/recordings/ui-layout/one.json' }]);
		assert.deepEqual(byName.Layout.passing, [{ name: 'two', path: 'data/studio/recordings/ui-layout/two.json' }]);
		// (an unrecorded pixel scene is two misses: its values and its picture)
		assert.deepEqual([byName.Drawing.total, byName.Drawing.match, byName.Drawing.failing.map((f) => f.name)], [2, 0, ['paint', 'paint (pixels)']]);
		assert.deepEqual([byName.Text.total, byName.Text.match], [2, 0]);
		assert.deepEqual(results.Layout.one, { lines: ['A: 1', 'B: 2'], differ: [[1, 'B: 3']] });
		const data = { schema: 1, engine: 'r-interface', repo: 'o/r', commit: 'abc', version: '1', measured: '2026-12-16T00:00:00Z', categories: [category] };
		assert.deepEqual(validate(data), []);
		assert.deepEqual(validateResults(data, { schema: 1, engine: 'r-interface', commit: 'abc', categories: { studio: results } }), []);
		writeFileSync(join(records, 'studio-recordings.json'), JSON.stringify({ schema: 1, scenes: { 'ui-layout/one': scenes['ui-layout/one'] } }));
		assert.throws(() => studioCategory(records, { published }), /has no scene ui-layout\/two/);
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
	assert.match(textRefusal(text('whole'), null).note, /^not checked/);
	assert.equal(textRefusal({ fonts: false, recorded: {} }, 'whole'), null);
	// (refused: listed apart, in no count; its values still count)
	const records = mkdtempSync(join(tmpdir(), 'r-interface-studio-refused-'));
	try {
		const data = { schema: 1, question: 'q', viewport: [10, 10], run_id: 'PUB', fixture: 'print("PUB")', wants_pixels: true, recorded: { studio: 'Roblox Studio 0.751.1', folder: 'ui-text/words/2026-12-16-x', text_drawing: 'quarter' }, rows: [['T', 3]], pixels: { file: 'words.studio.png', scale: 1 } };
		const published = [{ area: 'ui-text', scene: 'words', file: 'data/studio/recordings/ui-text/words.json', data }];
		writeFileSync(join(records, 'studio-recordings.json'), JSON.stringify({ schema: 1, scenes: { 'ui-text/words': { values: { total: 1, match: 1, differ: [], extra: [] }, pixels: { refused: 'drawn the other way' } } } }));
		const { category } = studioCategory(records, { published });
		const group = category.groups.find((g) => g.name === 'Text');
		assert.deepEqual([group.total, group.match, group.unscored], [1, 1, [{ name: 'words (pixels)', reason: 'drawn the other way' }]]);
		assert.deepEqual(validate({ schema: 1, engine: 'r-interface', repo: 'o/r', commit: 'abc', version: '1', measured: '2026-12-16T00:00:00Z', categories: [category] }), []);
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
