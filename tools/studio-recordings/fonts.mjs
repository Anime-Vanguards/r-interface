#!/usr/bin/env node
// Fonts for a machine without Roblox Studio (CI), so the recorded scenes with text can run there:
//
//   node tools/studio-recordings/fonts.mjs --out <folder>      then R_INTERFACE_ROBLOX_CONTENT=<folder>
//
// Source Sans Pro, Montserrat, Arimo and Roboto Mono are open fonts (SIL Open Font License 1.1, Apache License 2.0). They are
// downloaded from github.com/google/fonts, each file checked against fonts.json's SHA-256, with their license texts beside
// them. Nothing comes from a Roblox install and no font is kept in this repository. The family files are written here, from
// the weights in the file names.
//
// The revision is the same for every family: the last one that had all four as a file per weight and style, which is how
// r-interface reads a family (the next one, google/fonts 70b0fc8, replaced them with variable fonts). It was not picked by
// what matches: a scene whose text differs with these files is a miss.
//
// Builder Sans has no such source (its license covers making content for Roblox), so run.mjs leaves the scenes that use
// it unchecked on such a machine, and the page counts them as misses.
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const LIST = join(dirname(fileURLToPath(import.meta.url)), 'fonts.json');
const WEIGHTS = { Thin: 100, ExtraLight: 200, Light: 300, Regular: 400, Medium: 500, SemiBold: 600, Bold: 700, ExtraBold: 800, Black: 900 };

// "SemiBoldItalic" as { weight: 600, style: "italic" }
export function faceOf(name) {
	const italic = name.endsWith('Italic');
	const weight = WEIGHTS[italic ? name.slice(0, -6) || 'Regular' : name];
	if (!weight) throw new Error(`fonts: no weight in "${name}"`);
	return { weight, style: italic ? 'italic' : 'normal' };
}

// The family file r-interface reads (fonts/families/<family>.json) for a family's font files
export function familyFile(family, files) {
	return {
		name: family,
		faces: files.map((file) => {
			const name = file.replace(/\.ttf$/, '').split('-')[1];
			return { name, ...faceOf(name), assetId: `rbxasset://fonts/${file}` };
		}),
	};
}

const digest = (bytes) => createHash('sha256').update(bytes).digest('hex');

async function download(url) {
	for (let attempt = 1; ; attempt++) {
		try {
			const response = await fetch(url);
			if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
			return Buffer.from(await response.arrayBuffer());
		} catch (error) {
			if (attempt === 4) throw error;
			await new Promise((done) => setTimeout(done, attempt * 2000));
		}
	}
}

export async function prepareFonts(out, { list = JSON.parse(readFileSync(LIST, 'utf8')), get = download } = {}) {
	const fonts = join(out, 'fonts');
	mkdirSync(join(fonts, 'families'), { recursive: true });
	mkdirSync(join(out, 'licenses'), { recursive: true });
	for (const { family, folder, license, files } of list.families) {
		const wanted = [[license.file, join(out, 'licenses', `${family}-${license.file}`), license.sha256], ...Object.entries(files).map(([path, sha256]) => [path, join(fonts, path.split('/').pop()), sha256])];
		await Promise.all(wanted.map(async ([path, file, sha256]) => {
			if (existsSync(file) && digest(readFileSync(file)) === sha256) return;
			const bytes = await get(`https://raw.githubusercontent.com/${list.repository}/${list.revision}/${folder}/${path}`);
			if (digest(bytes) !== sha256) throw new Error(`fonts: ${folder}/${path} is not the file fonts.json names (SHA-256 ${digest(bytes)})`);
			writeFileSync(file, bytes);
		}));
		writeFileSync(join(fonts, 'families', `${family}.json`), `${JSON.stringify(familyFile(family, Object.keys(files).map((path) => path.split('/').pop())), null, '\t')}\n`);
	}
	return out;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
	const at = process.argv.indexOf('--out');
	if (at < 0 || !process.argv[at + 1]) { console.error('usage: fonts.mjs --out <folder>'); process.exit(1); }
	prepareFonts(resolve(process.argv[at + 1])).then((out) => console.log(`fonts: ${out}`)).catch((error) => { console.error(error.message); process.exit(1); });
}
