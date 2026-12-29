import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';

const read = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');

function flatten(messages, prefix = '') {
	return Object.entries(messages).flatMap(([key, value]) =>
		typeof value === 'string' ? [[prefix + key, value]] : flatten(value, prefix + key + '.')
	);
}

const en = new Map(flatten(JSON.parse(read('i18n/en.json'))));
const fr = new Map(flatten(JSON.parse(read('i18n/fr.json'))));

test('French has every English string, with the same values in it', () => {
	const values = text => [...new Set(text.match(/\{\w+\}/g))].sort();
	for (const [key, text] of en) {
		assert.ok(fr.has(key), `${key} is missing`);
		assert.deepEqual(values(fr.get(key)), values(text), key);
	}
});

test('every string the interface asks for exists', () => {
	const files = readdirSync(new URL('../app', import.meta.url), { recursive: true }).filter(file => /\.(svelte|js)$/.test(file));
	for (const file of files) {
		for (const [, key] of read('app/' + file).matchAll(/\$_\('([^']+)'(?=[,)])/g)) {
			assert.ok(en.has(key), `${key} in ${file}`);
		}
	}
});

test('every error the backend can show has a string', () => {
	for (const file of ['src-tauri/sbox-addon/src/error.rs', 'src-tauri/src/steam/publishing.rs', 'src-tauri/src/steam/downloads.rs', 'src-tauri/src/extract.rs']) {
		for (const [key] of read(file).matchAll(/ERR_\w+/g)) {
			assert.ok(en.has(key), `${key} in ${file}`);
		}
	}
});

test('no language still talks about the files of the other game', () => {
	for (const file of readdirSync(new URL('../i18n', import.meta.url))) {
		for (const [key, text] of flatten(JSON.parse(read('i18n/' + file)))) {
			assert.doesNotMatch(text, /GMA|gmad|GLua|Garry/, `${key} in ${file}`);
			assert.ok(en.has(key), `${key} in ${file}`);
		}
	}
});
