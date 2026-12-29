<script>
	import { Steam } from '../steam.js';
	import { _ } from 'svelte-i18n';
	import filesize from 'filesize';
	import Dead from './Dead.svelte';
	import SteamID from 'steamid';
	import { LinkOut } from 'akar-icons-svelte';
	import { invoke } from '@tauri-apps/api/core';
	import Timestamp from './Timestamp.svelte';
	import { onDestroy } from 'svelte';
	import { startExtraction } from '../extraction.js';
	import Loading from './Loading.svelte';
	import Modal from './Modal.svelte';
	import Addon from './Addon.svelte';
	import FileBrowser from './FileBrowser.svelte';
	import DestinationSelect from './DestinationSelect.svelte';
	import { writable } from 'svelte/store';

	export let active = false;
	export let promises;
	export let cancel;

	let subscriptions = [];
	onDestroy(() => subscriptions.forEach(subscription => subscription()));

	let addonSize;
	let addonPath;
	let entriesList = writable([]);

	function openEntry(file) {
		if (addonPath) invoke('open_addon_file', { path: addonPath, file });
	}

	function extractAddon(dest) {
		destinationSelect = false;
		if (addonPath) startExtraction(addonPath, addonSize, dest);
	}

	let destinationSelect = false;
	function chooseDestination() {
		destinationSelect = true;
	}

	let addon = new Promise(() => {});
	async function updateEntries(workshop, installed) {
		const path = installed?.path ?? workshop?.localFile ?? null;
		addonPath = path;
		addonSize = installed?.size ?? workshop?.size ?? 0;
		$entriesList = [];
		if (path) {
			const files = await invoke('list_addon_files', { path }).catch(() => []);
			// Another addon may have been opened since
			if (addonPath === path) $entriesList = files;
		}
	}
	let opened = 0;
	function updatePromises(promises) {
		const [workshop, installed] = promises;
		const current = ++opened;

		let workshopData = null;
		let installedData = null;

		workshop?.then(data => {
			if (current !== opened) return data;
			workshopData = data;
			addon = Promise.resolve([workshopData, installedData]);
			updateEntries(workshopData, installedData);
			return data;
		});

		installed?.then(data => {
			if (current !== opened) return data;
			installedData = data;
			addon = Promise.resolve([workshopData, installedData]);
			updateEntries(workshopData, installedData);
			return data;
		});
	}
	updatePromises($promises);
	onDestroy(promises.subscribe(updatePromises));

	/** The kind of item first. Tags like `target_ident:facepunch.sandbox` are for the game, not for people. */
	function tagsOf(workshop, installed) {
		const tags = [installed?.type, ...(workshop?.tags ?? [])].filter(tag => tag && !tag.includes(':'));
		return tags.filter((tag, i) => tags.findIndex(other => other.toLowerCase() === tag.toLowerCase()) === i);
	}

	function open() {
		invoke('open_file_location', { path: addonPath });
	}

	function interceptCancel() {
		destinationSelect = false;
		cancel();
	}
</script>

<Modal id="addon-preview" {active} cancel={interceptCancel}>
	{#await addon}
		<Loading size="2rem"/>
	{:then [workshop, installed]}
		{#if !workshop && !installed}
			<Dead size="2rem"/>
		{:else}
			<div id="content">
				<div id="sidebar">
					<div class="extract-btn" on:click={chooseDestination}>{$_('extract')}</div>
					<div id="addon" class="hide-scroll">
						<div><Addon previewing={true} workshopData={$promises[0]} installedData={$promises[1]} fallbackName={installed ? (installed.title ?? installed.extractedName) : null}/></div>
						<div id="tags">
							{#each tagsOf(workshop, installed) as tag}
								<div class="tag {tag.toLowerCase()}">{tag}</div>
							{/each}
						</div>
						<table id="addon-info">
							<tbody>
								{#if installed && installed.size > 0}
									<tr>
										<th>{$_('size')}</th>
										<td>{filesize(installed.size)}</td>
									</tr>
								{:else if workshop && workshop.size > 0}
									<tr>
										<th>{$_('size')}</th>
										<td>{filesize(workshop.size)}</td>
									</tr>
								{/if}
								{#if workshop}
									{#if workshop.owner}
										<tr>
											<th>{$_('author')}</th>
											<td>
												<a target="_blank" class="nostyle" href="https://steamcommunity.com/profiles/{workshop.owner.steamid64}">
													<img id="avatar" src="data:image/png;base64,{workshop.owner.avatar}"/>
													<span>{workshop.owner.name}</span>
												</a>
											</td>
										</tr>
									{:else if workshop.steamid64}
										<tr>
											<th>{$_('author')}</th>
											<td>
												{#await Steam.getSteamUser(workshop.steamid64)}
													<div id="author-loading">
														<a target="_blank" class="nostyle" href="https://steamcommunity.com/profiles/{workshop.steamid64}">
															<img id="avatar" src="/img/steam_anonymous.jpg"/>
															{new SteamID(workshop.steamid64).getSteam2RenderedID(true)}
														</a>
													</div>
												{:then owner}
													<a target="_blank" class="nostyle" href="https://steamcommunity.com/profiles/{workshop.steamid64}">
														<img id="avatar" src="data:image/png;base64,{owner.avatar}"/>
														<span>{owner.name}</span>
													</a>
												{:catch}
													<div id="author-loading">
														<a target="_blank" class="nostyle" href="https://steamcommunity.com/profiles/{workshop.steamid64}">
															<img id="avatar" src="/img/steam_anonymous.jpg"/>
															{new SteamID(workshop.steamid64).getSteam2RenderedID(true)}
														</a>
													</div>
													&nbsp;<Dead inline="true"/>
												{/await}
											</td>
										</tr>
									{/if}
									{#if workshop.timeCreated}
										<tr>
											<th>{$_('created')}</th>
											<td><Timestamp unix={workshop.timeCreated}/></td>
										</tr>
									{/if}
									{#if workshop.timeUpdated && workshop.timeUpdated != workshop.timeCreated}
										<tr>
											<th>{$_('updated')}</th>
											<td><Timestamp unix={workshop.timeUpdated}/></td>
										</tr>
									{/if}
								{/if}
							</tbody>
						</table>
						{#if (installed && installed.id) || workshop}
							<div id="ws-link"><a class="color" href="https://steamcommunity.com/sharedfiles/filedetails/?id={installed?.id ?? workshop.id}" target="_blank">{$_('steam_workshop')}<LinkOut size=".8rem"/></a></div>
						{/if}
						{#if workshop && workshop.description}
							<p id="description" class="select">{workshop.description}</p>
						{/if}
					</div>
				</div>

				{#if installed || workshop.localFile}
					<FileBrowser browsePath={addonPath} {entriesList} {open} {openEntry} size={addonSize}/>
				{:else}
					<Dead size="2rem"/>
				{/if}
			</div>

			<DestinationSelect active={destinationSelect} cancel={() => destinationSelect = false} callback={extractAddon} text={$_('extract')} extractedName={installed?.extractedName} />
		{/if}
	{/await}
</Modal>

<style>
	:global(#addon-preview > .hide-scroll) {
		max-width: 100%;
   		max-height: 100%;
		width: 63rem;
		height: 44rem;
	}
	@media (max-width: 63rem), (max-height: 44rem) {
		:global(#addon-preview > .hide-scroll) {
			width: 100%;
			height: 100%;
		}
	}
	:global(#addon-preview) #content {
		display: flex;
		background-color: #131313;
		height: 100%;
		box-shadow: rgba(0, 0, 0, .24) 0px 3px 8px;
	}
	:global(#addon-preview > div > .dead), :global(#addon-preview > div > .loading) {
		position: absolute;
	}
	:global(#addon-preview > div) {
		border-top-left-radius: 0 !important;
	}

	#addon {
		width: 17rem;
		padding: 1.5rem;
		box-shadow: 0 0 10px 5px rgba(0, 0, 0, .25);
		background-color: #212121;
		z-index: 2;
		flex: 1;
	}
	#addon :global(.addon #card) {
		padding: 0;
	}

	#addon-info {
		text-align: left;
		border-spacing: 1rem;
	}

	#addon #tags {
		line-height: 1.7rem;
		margin-top: 1rem;
	}
	#addon-info {
		border-spacing: .5rem;
		margin: .5rem -.5rem -.5rem -.5rem;
	}

	#addon #description {
		margin: 0;
		margin-top: .8rem;
		white-space: pre-line;
		color: #888;
	}

	#addon #avatar, #addon #avatar + span {
		vertical-align: middle;
		width: 1.5rem;
		border-radius: 50%;
	}
	#addon #avatar {
		margin-right: .2rem;
	}

	#ws-link {
		margin-top: 1rem;
		margin-bottom: 1rem;
		text-align: center;
	}
	#ws-link :global(.icon) {
		margin-left: .2rem;
	}

	:global(#addon-preview) #sidebar {
		display: flex;
		flex-direction: column;
		overflow: hidden;
	}
	.extract-btn {
		padding: .7rem;
		text-align: center;
		background-color: var(--neutral);
		z-index: 3;
		box-shadow: 0 0 5px rgba(0, 0, 0, .1);
		cursor: pointer;
		text-shadow: 0px 1px 0px rgba(0, 0, 0, .6);
		line-height: 1;
		transition: background-color .5s;
	}
	.extract-btn.disabled {
		background-color: rgb(59, 59, 59);
	}

	:global(#addon > .loading:first-child) {
		margin-bottom: .8rem !important;
	}

	#author-loading {
		display: flex;
		width: 100%;
	}
	#author-loading > a {
		flex: 1;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
