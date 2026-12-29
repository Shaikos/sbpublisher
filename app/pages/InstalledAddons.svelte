<script>
	import { writable } from 'svelte/store';
	import { Steam } from '../steam';
	import AddonScroller from '../components/AddonScroller.svelte';
	import PreviewAddon from '../components/PreviewAddon.svelte';

	let page = 0;
	function next() {
		return Steam.getInstalledAddons(++page);
	}

	let previewingAddon = false;
	const promises = writable([new Promise(() => {}), new Promise(() => {})]);
	function onClick(_, workshop, installed) {
		previewingAddon = true;
		$promises = [workshop, installed];
	}
</script>

<AddonScroller next={next} {onClick}/>

<PreviewAddon active={previewingAddon} {promises} cancel={() => previewingAddon = false}/>
