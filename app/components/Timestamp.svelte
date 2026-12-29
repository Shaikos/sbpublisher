<script>
	import { DateTime } from "luxon";
	import { onDestroy } from "svelte";
	import { _, locale } from "svelte-i18n";
	import { tippyFollow } from "../tippy.js";

	export let unix;
	export let absolute = false;
	export let elapsed = false;

	// The Korean file is named after the country, not the language
	const date = DateTime.fromSeconds(unix).setLocale($locale === 'kr' ? 'ko' : $locale);

	let interval;
	onDestroy(() => window.clearInterval(interval));

	let timestampStr = absolute ? date.toLocaleString(DateTime.DATETIME_FULL) : '';
	if (!absolute) {
		function updateTimestamp() {
			if (DateTime.now() - date < 1000) {
				if (elapsed) {
					timestampStr = elapsed + 'ms';
				} else {
					timestampStr = $_('time_just_now');
				}
			} else {
				timestampStr = date.toRelative();
			}
		}
		updateTimestamp();

		interval = window.setInterval(updateTimestamp, unix < 60 ? 5000 : 59000);
	}
</script>

<span class="timestamp" use:tippyFollow={!absolute && date.toLocaleString(DateTime.DATETIME_FULL)}>{timestampStr}</span>

<style>
	.timestamp {
		text-decoration: underline;
		text-underline-offset: 5px;
		text-decoration-style: dotted;
	}
</style>
