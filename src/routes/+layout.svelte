<script lang="ts">
	import "../app.css";
	import { onMount } from "svelte";
	import { ModeWatcher } from "mode-watcher";
	import FolderBrowser from "#lib/components/library/FolderBrowser.svelte";
	import Login from "#lib/components/library/Login.svelte";
	import { Toaster } from "#lib/components/ui/sonner";
	import * as Tooltip from "#lib/components/ui/tooltip";
	import UpdateDialog from "#lib/components/update/UpdateDialog.svelte";
	import { platform } from "#lib/platform";
	import { session } from "#lib/platform/session.svelte";
	import { updater } from "#lib/updater.svelte";

	let { children } = $props();

	onMount(() => void platform.init().then(() => updater.init()));
</script>

<ModeWatcher />
<Tooltip.Provider delayDuration={500} skipDelayDuration={150}>
	{#if session.started}
		{@render children()}
		<UpdateDialog />
		{#if platform.kind === "web"}<FolderBrowser />{/if}
	{/if}
	{#if session.ready && !session.authenticated}<Login />{/if}
</Tooltip.Provider>
<Toaster position="bottom-right" closeButton />
