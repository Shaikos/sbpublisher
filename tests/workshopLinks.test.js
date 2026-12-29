import { test } from 'node:test';
import assert from 'node:assert/strict';
import { workshopIds } from '../app/workshopLinks.js';

test('finds ids and links, once each', () => {
	const text = `3865509639, https://steamcommunity.com/sharedfiles/filedetails/?id=3865787434
		https://steamcommunity.com/workshop/filedetails/?id=3865894751&searchtext=hud 3865509639
		http://www.steamcommunity.com/sharedfiles/filedetails/3865940267`;
	assert.deepEqual(workshopIds(text), [3865509639, 3865787434, 3865894751, 3865940267]);
});

test('keeps the order they were pasted in', () => {
	assert.deepEqual(workshopIds('30\n4\n100'), [30, 4, 100]);
});

test('finds nothing in anything else', () => {
	for (const text of ['', '  ', 'hello', '0', 'https://example.com/?id=42', 'https://steamcommunity.com/id/42']) {
		assert.deepEqual(workshopIds(text), [], text);
	}
});
