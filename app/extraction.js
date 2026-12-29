import { invoke } from '@tauri-apps/api/core';
import filesize from 'filesize';
import { get } from 'svelte/store';
import { _ } from 'svelte-i18n';
import { translateError } from './i18n';
import { taskMessage, Transaction } from './transactions';

/** Copies an installed item, and shows it in the tasks. */
export function startExtraction(path, size, dest) {
	invoke('extract_addon', { path, dest }).then(
		id => new Transaction(id, transaction => get(_)('extracting_progress', { values: {
			pct: transaction.progress,
			data: filesize((transaction.progress / 100) * size),
			dataTotal: filesize(size)
		}})),
		error => taskMessage(translateError(error))
	);
}
