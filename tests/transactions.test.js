import { test } from 'node:test';
import assert from 'node:assert/strict';

// Just enough of Tauri for the module to load. Nothing answers.
globalThis.window = {
	outerHeight: 1080,
	addEventListener() {},
	__TAURI_INTERNALS__: { invoke: () => new Promise(() => {}), transformCallback: () => 0 },
};
const { Transaction } = await import('../app/transactions.js');

const collect = transaction => {
	const events = [];
	transaction.listen(event => events.push(event));
	return events;
};

test('someone listening after the end still hears about it', () => {
	const failed = new Transaction(1);
	const first = collect(failed);
	failed.setError('ERR_UNKNOWN', 5);
	assert.deepEqual(first, [{ error: 'ERR_UNKNOWN', data: 5 }]);
	assert.deepEqual(collect(failed), [{ error: 'ERR_UNKNOWN', data: 5 }]);

	const finished = new Transaction(2);
	collect(finished);
	finished.setFinished(null);
	assert.deepEqual(collect(finished), [{ finished: true, data: null }]);

	const cancelled = new Transaction(3);
	collect(cancelled);
	cancelled.cancel(true);
	assert.deepEqual(collect(cancelled), [{ cancelled: true }]);
});

test('nobody hears about the end twice', () => {
	const transaction = new Transaction(4);
	transaction.setError('ERR_UNKNOWN', null);
	assert.deepEqual(collect(transaction), [{ error: 'ERR_UNKNOWN', data: null }]);
});
