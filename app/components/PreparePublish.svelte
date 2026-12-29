<script context="module">
	import { writable } from 'svelte/store';

	export const isPublishing = writable(false);
	export const remountAddonScroller = writable(false);
</script>

<script>
	import { _ } from 'svelte-i18n';
	import Modal from '../components/Modal.svelte';
	import { CircleAlert, CloudUpload, Cross, Folder, LinkOut } from 'akar-icons-svelte';
	import { tippyFollow, tippy } from '../tippy';
	import * as dialog from '@tauri-apps/plugin-dialog';
	import { invoke } from '@tauri-apps/api/core';
	import { playSound } from '../sounds';
	import FileBrowser from './FileBrowser.svelte';
	import { Transaction } from '../transactions';
	import filesize from 'filesize';
	import Loading from './Loading.svelte';
	import { translateError } from '../i18n';
	import { Steam } from '../steam';
	import { onMount } from 'svelte';

	// The item picked in the list, null for a new one
	export let updatingAddon;
	export let preparePublish;

	const VISIBILITIES = ['public', 'friendsOnly', 'private', 'unlisted'];

	let path = '';
	let pathError = null;
	// What the backend found in the folder
	let project = null;
	const files = writable([]);

	// The item being updated as it is online, null when publishing a new one
	let item = null;
	let itemError = null;
	let notice = null;

	let title = '';
	let description = '';
	let visibility = 'unlisted';
	let changes = '';

	let iconPath = null;
	let iconPreview = null;
	let canUpscale = false;
	let upscale = AppSettings.upscale_addon_icon;

	let loading = false;
	let confirming = false;

	$: ready = !loading && !!project && !pathError && !itemError && title.trim().length > 0;
	$: warnings = project?.warnings ?? [];
	$: upscaling = canUpscale && upscale;

	function togglePreparePublish() {
		$preparePublish = !$preparePublish;
	}

	function showItem(published) {
		item = published;
		itemError = null;
		title = published?.title ?? project?.title ?? '';
		// Text areas only have \n
		description = (published?.description ?? '').replace(/\r\n?/g, '\n');
		visibility = published?.visibility ?? 'unlisted';
		changes = '';
		iconPath = null;
		iconPreview = published?.previewUrl ?? null;
		canUpscale = false;
	}

	function showProject(found, error) {
		project = found;
		pathError = error;
		$files = found?.files ?? [];
		confirming = false;
	}

	// Picking something else while Steam answers makes the answer worthless
	let request = 0;

	async function load(newPath, picked, sound) {
		const current = ++request;
		loading = true;
		path = newPath;
		notice = null;

		let found = null, error = null;
		if (newPath.length > 0) {
			try {
				found = await invoke('inspect_project', { path: newPath });
			} catch (err) {
				error = translateError(err);
			}
			if (current !== request) return;
		}

		let id = picked;
		if (found && picked == null) {
			// The second one is for a project whose .sbproj could not be written
			id = found.workshopId ?? idFromPath(newPath);
		} else if (found?.workshopId && found.workshopId !== picked) {
			error = translateError('ERR_SBOX_OTHER_ITEM', found.workshopId);
			found = null;
		}

		// Keep a title the user typed, but not the one of the previous project
		const typedTitle = item === null && title.trim().length > 0 && title !== project?.title;
		showProject(found, error);
		itemError = null;

		if (id == null) {
			if (item) showItem(null);
			else if (found && !typedTitle) title = found.title;
		} else if (item?.id !== id) {
			try {
				const published = await invoke('get_published_addon', { id });
				if (current !== request) return;
				if (published.mine) {
					showItem(published);
					if (picked == null) notice = $_('project_linked');
				} else if (picked == null) {
					showItem(null);
					notice = $_('project_link_dead');
				} else {
					itemError = translateError('ERR_ITEM_NOT_YOURS');
				}
			} catch (err) {
				if (current !== request) return;
				if (picked == null && err === 'ERR_ITEM_NOT_FOUND') {
					showItem(null);
					notice = $_('project_link_dead');
				} else {
					itemError = translateError(err);
				}
			}
		}

		loading = false;
		if (sound) playSound(pathError || itemError ? 'error' : 'success');
	}

	function idFromPath(path) {
		const id = Object.keys(AppSettings.my_workshop_local_paths).find(id => AppSettings.my_workshop_local_paths[id] === path);
		return id == null ? null : Number(id);
	}

	function changePath(newPath) {
		return load(newPath.trim(), $updatingAddon?.id ?? null, true);
	}

	function browseAddon() {
		dialog.open({ directory: true }).then(path => {
			if (path && path.length > 0) changePath(path);
		});
	}

	onMount(() => updatingAddon.subscribe(picked => {
		item = null;
		project = null;
		showItem(null);
		if (picked) {
			// Something to look at while Steam answers
			title = picked.title;
			iconPreview = picked.previewUrl;
		}
		load(picked ? AppSettings.my_workshop_local_paths[picked.id] ?? '' : '', picked?.id ?? null, false);
	}));

	function browseIcon() {
		dialog.open({

			filters: [{
				extensions: ['jpg', 'jpeg', 'png', 'gif'],
				name: $_('icon_file_pick')
			}]

		}).then(path => {
			if (path) {
				invoke('verify_icon', { path }).then(([base64, can_upscale]) => {
					canUpscale = can_upscale;
					iconPath = path;
					iconPreview = base64;
				}, transactionId => new Transaction(transactionId, () => ''));
			}
		});
	}

	function removeIcon() {
		iconPath = null;
		iconPreview = item?.previewUrl ?? null;
		canUpscale = false;
	}

	function openEntry(entry) {
		const file = $files.find(file => file.path === entry);
		if (file) invoke('open', { path: file.source });
	}

	function openAddon() {
		invoke('open', { path });
	}

	function track(transactionId, onFinished) {
		const size = project?.size ?? 0;
		const transaction = new Transaction(transactionId, transaction => {
			return $_(transaction.status ?? 'PUBLISH_PROCESSING_ICON', { values: {
				pct: transaction.progress,
				data: filesize((transaction.progress / 100) * size),
				dataTotal: filesize(size)
			}});
		});

		transaction.listen(event => {
			const published = event.finished || event.error === 'ERR_SBOX_LINK_NOT_SAVED';
			if (event.finished || event.error || event.cancelled) $isPublishing = false;
			if (published) {
				$remountAddonScroller = true;
				Steam.MyWorkshop = [];
				onFinished(event);
			}
		});
	}

	// Only what the user changed, so an update never undoes something done on Steam's website
	function changed(value, online) {
		return item && value.trim() === (online ?? '').replace(/\r\n?/g, '\n').trim() ? null : value.trim();
	}

	function publish() {
		if (!ready || $isPublishing) return;
		if (warnings.length > 0 && !confirming) {
			confirming = true;
			playSound('alert');
			return;
		}
		confirming = false;
		$isPublishing = true;
		playSound('success');

		const publishedPath = path;
		invoke('publish_addon', { request: {
			path,
			updateId: item?.id ?? null,
			title: changed(title, item?.title),
			description: changed(description, item?.description),
			visibility: visibility === item?.visibility ? null : visibility,
			iconPath,
			upscale: upscaling,
			changes: item && changes.trim().length > 0 ? changes.trim() : null,
		}}).then(transactionId => track(transactionId, event => {
			// It has an item now: show it, so publishing again updates it
			if (path !== publishedPath) return;
			item = null;
			load(path, event.error ? event.data : $updatingAddon?.id ?? null, false);
		}), error => {
			$isPublishing = false;
			itemError = translateError(String(error));
		});
	}

	function publishIcon() {
		if ($isPublishing || !iconPath || !item) return;
		$isPublishing = true;
		playSound('success');

		invoke('publish_icon', { iconPath, upscale: upscaling, addonId: item.id }).then(transactionId => track(transactionId, () => {
			iconPath = null;
			canUpscale = false;
		}));
	}

	function describeWarning({ kind, path, owner, size }) {
		return $_('publish_warning.' + kind, { values: { path, owner, size: filesize(size ?? 0) } });
	}
</script>

<Modal id="prepare-publish" active={$preparePublish} cancel={togglePreparePublish}>
	<div id="details-container" class="hide-scroll">
		{#if item}
			<div id="ws-link"><a class="color" href="https://steamcommunity.com/sharedfiles/filedetails/?id={item.id}" target="_blank">{$_('workshop_page')}<LinkOut size=".8rem"/></a></div>
		{/if}

		<div id="icon-container" on:click={browseIcon}>
			<div id="addon-icon-background" style="background-image: url('{iconPreview ?? '/img/sbpublisher_default_icon.png'}')"></div>
			<div id="addon-icon" class:upscale={upscaling}>
				<img src={iconPreview ?? '/img/sbpublisher_default_icon.png'} alt=""/>
				{#if upscaling}
					<img src="/img/sbpublisher_default_icon.png" alt=""/>
				{/if}
			</div>
		</div>
		<div id="icon-browse-container">
			{#if iconPath}
				<div id="icon-browse" on:click={removeIcon}><Cross size="1rem"/>{$_('remove_icon')}</div>
			{:else}
				<div id="icon-browse" on:click={browseIcon}><Folder size="1rem"/>{$_('browse')}</div>
			{/if}
			{#if item && !$isPublishing}
				<div id="icon-publish" on:click={publishIcon} use:tippy={$_('publish_icon')} class:disabled={!iconPath}><CloudUpload size="1rem"/></div>
			{/if}
		</div>
		<p>{$_('icon_instructions')}</p>
		<div id="upscale-container">
			<label class:disabled={!canUpscale}>
				<input type="checkbox" id="upscale" bind:checked={upscale} disabled={!canUpscale}/>
				{$_('upscale_addon_icon')}
			</label>
		</div>

		<div class="path-container" use:tippyFollow={pathError}>
			<input type="text" class:error={pathError} id="path" placeholder={$_('addon_path')} required on:change={e => changePath(e.target.value)} value={path}/>
			<div class="browse icon-button" on:click={browseAddon}><Folder size="1rem"/></div>
		</div>

		<select id="visibility" bind:value={visibility}>
			{#each VISIBILITIES as choice}
				<option value={choice}>{$_('visibility.' + choice)}</option>
			{/each}
		</select>

		<div id="publish-btn" on:click={publish} class:disabled={!ready || $isPublishing} use:tippyFollow={item ? $_('update_warning', { values: { title: item.title, id: item.id } }) : null}>
			{#if $isPublishing || loading}
				<Loading size="1.1rem"/>
			{:else if confirming}
				<CircleAlert size="1.1rem"/>{$_('publish_anyway')}
			{:else}
				<CloudUpload size="1.1rem"/>{$_(item ? 'update_exclamation' : 'publish_exclamation')}
			{/if}
		</div>
	</div>

	<div id="middle-column">
		<FileBrowser fileSelect={changePath} background={true} browsePath={project ? path : null} entriesList={files} {openEntry} open={openAddon} size={project?.size ?? 0}/>

		{#if warnings.length > 0}
			<div id="warnings" class="hide-scroll">
				<div class="title"><CircleAlert size="1rem"/>{$_('publish_warnings')}</div>
				{#each warnings as warning}
					<div>{describeWarning(warning)}</div>
				{/each}
			</div>
		{/if}
	</div>

	<div id="text-column">
		{#if pathError || itemError}
			<div class="notice error">{pathError ?? itemError}</div>
		{:else if notice}
			<div class="notice">{notice}</div>
		{/if}
		{#if project}
			<div class="notice">{$_('publish_target', { values: { target: project.target } })}</div>
		{/if}
		<input type="text" id="title" maxlength="128" placeholder={$_('addon_title')} bind:value={title}/>
		<textarea id="description" maxlength="7999" placeholder={$_('addon_description')} bind:value={description}></textarea>
		{#if item}
			<textarea id="changes" maxlength="7999" placeholder={$_('changelog')} bind:value={changes}></textarea>
		{/if}
	</div>
</Modal>

<style>
	:global(#prepare-publish > div) {
		display: flex;
		width: 70rem;
		min-height: 0;
		height: min-content;
		padding: 1.5rem;
	}
	@media (max-width: 70rem), (max-height: 44rem) {
		:global(#prepare-publish > .hide-scroll) {
			width: 100%;
			height: 100%;
			margin: 0;
			max-width: 100%;
			max-height: 100%;
		}
	}
	#details-container {
		width: 18rem;
		display: flex;
		flex-direction: column;
	}
	#middle-column {
		flex: 1;
		margin-left: 1.5rem;
		margin-right: 1.5rem;
		display: flex;
		flex-direction: column;
		min-width: 13rem;
	}

	#middle-column > :global(#file-browser) {
		border-radius: .4rem;
		overflow: hidden;
		flex: 1;
		flex-basis: 0;
	}

	input[type='text'] {
		appearance: none;
		font: inherit;
		border-radius: 4px;
		border: none;
		background: rgba(255,255,255,.1);
		box-shadow: 0px 0px 2px 0px rgba(0, 0, 0, .4);
		padding: .7rem;
		color: #fff;
		font-size: .85em;
		width: 100%;
	}
	input[type='text'][disabled] {
		opacity: 0.5;
	}
	input[type='text']:focus {
		box-shadow: inset 0 0 0px 1.5px #127cff;
		outline: none;
	}
	input[type='text'].error {
		outline: none !important;
		box-shadow: inset 0 0 0px 1.5px var(--error) !important;
	}
	.path-container {
		display: flex;
	}
	.path-container > input {
		flex: 1;
	}
	.browse {
		margin-left: .75rem;
		padding: .7rem;
		width: 2.4rem;
		height: 2.4rem;
		display: flex;
	}
	#icon-container {
		position: relative;
		overflow: hidden;
		cursor: pointer;
		background-color: #101010;
		box-shadow: inset 0 0 6px 2px rgb(0 0 0 / 20%);
		border: 1px solid #101010;
		border-radius: .4rem;
	}
	#icon-browse-container {
		display: flex;
	}
	#icon-browse {
		flex: 1;
	}
	#icon-browse, #icon-publish {
		cursor: pointer;
		background: #313131;
		box-shadow: 0px 0px 2px 0px rgb(0 0 0 / 40%);
		border-radius: 4px;
		padding: .7rem;
		display: flex;
		align-items: center;
		justify-content: center;
	}
	#icon-publish {
		margin-left: .5rem;
		background-color: var(--neutral);
		transition: background-color .5s;
	}
	#icon-publish.disabled {
		cursor: default;
		background-color: #313131;
	}
	#icon-browse:active, #icon-publish:active {
		background: #252525;
	}
	#icon-browse > :global(.icon) {
		margin-right: .5rem;
	}
	#addon-icon {
		width: 100%;
		height: 15rem;
		position: relative;
		max-height: 100%;
	}
	#addon-icon img {
		background-image: url('/img/transparency.svg');
		margin: auto;
		top: 0;
		left: 0;
		right: 0;
		bottom: 0;
		max-width: 100%;
		max-height: 100%;
		display: block;
	}
	#addon-icon:not(.upscale) img {
		position: absolute;
	}
	#addon-icon.upscale {
		width: max-content;
		height: 15rem;
		position: relative;
		display: block;
		margin: auto;
	}
	#addon-icon.upscale img {
		height: 100%;
	}
	#addon-icon.upscale > img:first-child {
		position: absolute;
		width: 100%;
	}
	#addon-icon.upscale > img:last-child {
		opacity: 0;
	}
	#addon-icon-background {
		position: absolute;
		width: calc(100% + 10px);
		height: calc(100% + 10px);
		background-size: cover;
		background-position: 50% 50%;
		filter: blur(5px);
		left: -5px;
		top: -5px;
		z-index: 0;
	}

	p {
		white-space: pre-line;
		line-height: 1.6;
		margin-top: 0;
		margin-bottom: 0;
		text-align: center;
	}

	#details-container > *:not(:last-child) {
		margin-bottom: 1rem;
	}

	select {
		-webkit-appearance: none;
		-moz-appearance: none;
		appearance: none;
		font: inherit;
		border-radius: 4px;
		border: none;
		background: rgba(255,255,255,.1);
		box-shadow: 0px 0px 2px 0px rgb(0 0 0 / 40%);
		padding: .7rem;
		color: #fff;
		font-size: .85em;
		width: 100%;
		cursor: pointer;
		text-align: center;
		text-align-last: center;
	}
	select:focus {
		box-shadow: inset 0 0 0px 1.5px #127cff;
		outline: none;
	}
	option {
		background: #313131;
		color: #fff;
	}
	option:hover {
		background: #CECECE;
		color: #313131;
	}
	#publish-btn {
		padding: .7rem;
		text-align: center;
		background-color: var(--neutral);
		z-index: 3;
		box-shadow: 0 0 5px rgba(0, 0, 0, .1);
		cursor: pointer;
		text-shadow: 0px 1px 0px rgba(0, 0, 0, .6);
		line-height: 1;
		border-radius: 4px;
		transition: background-color .5s;
	}
	#publish-btn.disabled {
		background-color: #313131;
	}
	#publish-btn > :global(.icon) {
		margin-right: .25rem;
	}

	#upscale-container > label.disabled {
		opacity: .5;
	}
	#upscale-container > label:not(.disabled) {
		cursor: pointer;
	}
	#upscale-container > label {
		display: flex;
		justify-content: center;
	}
	#upscale-container input {
		margin-right: .5rem;
	}

	#ws-link {
		margin-bottom: 1.2rem;
		text-align: center;
	}
	#ws-link :global(.icon) {
		margin-left: .2rem;
	}
	#text-column {
		width: 18rem;
		display: flex;
		flex-direction: column;
	}
	#text-column > *:not(:last-child) {
		margin-bottom: 1rem;
	}
	textarea {
		appearance: none;
		color-scheme: dark;
		font: inherit;
		border-radius: 4px;
		border: none;
		background: rgba(255,255,255,.1);
		box-shadow: 0px 0px 2px 0px rgb(0 0 0 / 40%);
		padding: .7rem;
		color: #fff;
		font-size: .85em;
		width: 100%;
		min-height: 6rem;
		resize: none;
		display: block;
	}
	textarea:focus {
		box-shadow: inset 0 0 0px 1.5px #127cff;
		outline: none;
	}
	#description {
		flex: 2;
	}
	#changes {
		flex: 1;
	}
	.notice {
		font-size: .85em;
		opacity: .8;
	}
	.notice.error {
		color: #ff8080;
		opacity: 1;
	}
	#warnings {
		margin-top: 1rem;
		max-height: 9rem;
		overflow: auto;
		background-color: #292929;
		box-shadow: inset 0 0 6px 2px rgb(0 0 0 / 20%);
		border: 1px solid #101010;
		border-radius: .4rem;
		font-size: .85em;
	}
	#warnings > div {
		padding: .6rem;
		word-break: break-word;
	}
	#warnings > .title {
		display: flex;
		align-items: center;
		color: #ffc14d;
	}
	#warnings > .title > :global(.icon) {
		margin-right: .4rem;
	}
</style>
