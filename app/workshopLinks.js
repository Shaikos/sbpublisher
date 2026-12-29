const LINK = /^https?:\/\/(?:www\.)?steamcommunity\.com\/(?:sharedfiles\/filedetails|workshop(?:\/filedetails)?)(?:\/?\?(?:.*&)?id=(\d+)|\/(\d+)\/?$)/i;

/** The ids in some pasted text, be they alone or in Steam Workshop links. */
export function workshopIds(text) {
	const ids = new Set();
	for (const word of text.split(/[\s,]+/)) {
		const link = word.match(LINK);
		const id = parseInt(/^\d+$/.test(word) ? word : link?.[1] ?? link?.[2]);
		if (id) ids.add(id);
	}
	return [...ids];
}
