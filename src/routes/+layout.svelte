<script lang="ts">
	import "../app.css";
	import { onMount } from "svelte";
	import { page } from "$app/state";
	import { ModeWatcher } from "mode-watcher";
	import { appearance, defaultTheme } from "#lib/appearance.svelte";
	import AppIcon from "#lib/components/library/AppIcon.svelte";
	import FolderBrowser from "#lib/components/library/FolderBrowser.svelte";
	import Login from "#lib/components/library/Login.svelte";
	import Setup from "#lib/components/library/Setup.svelte";
	import { Button } from "#lib/components/ui/button";
	import { Toaster } from "#lib/components/ui/sonner";
	import * as Tooltip from "#lib/components/ui/tooltip";
	import UpdateDialog from "#lib/components/update/UpdateDialog.svelte";
	import { platform } from "#lib/platform";
	import { session } from "#lib/platform/session.svelte";
	import { start as startSync } from "#lib/reader/sync";
	import { updater } from "#lib/updater.svelte";

	let { children } = $props();

	let failed = $state(false);
	const standalone = $derived(page.route.id === "/app");

	onMount(() => void platform.init().then(() => updater.init(), () => (failed = true)));

	onMount(() => {
		const root = document.documentElement;
		const meta = document.querySelector('meta[name="theme-color"]');
		const paint = () => meta?.setAttribute("content", getComputedStyle(root).getPropertyValue("--background"));
		const observer = new MutationObserver(paint);
		observer.observe(root, { attributes: true, attributeFilter: ["class", "data-theme"] });
		paint();
		return () => observer.disconnect();
	});

	$effect(() => {
		if (session.started) appearance.init();
	});

	$effect(() => {
		if (session.started) startSync();
	});
</script>

<ModeWatcher {defaultTheme} />
<Tooltip.Provider delayDuration={500} skipDelayDuration={150}>
	{#if session.started || standalone}
		{@render children()}
	{/if}
	{#if session.started}
		<UpdateDialog />
		{#if platform.kind === "web"}<FolderBrowser />{/if}
	{/if}
	{#if session.ready && !session.authenticated && !standalone}
		{#if session.setup}<Setup />{:else}<Login />{/if}
	{/if}
	{#if failed}
		<div class="flex size-full items-center justify-center overflow-auto bg-background p-6">
			<div class="flex w-full max-w-xs flex-col items-center gap-8 py-8 text-center">
				<div class="flex flex-col items-center gap-4">
					<AppIcon class="size-20 drop-shadow-md" />
					<div>
						<h1 class="text-2xl font-semibold tracking-tight">Shelfmark</h1>
						<p class="mt-1 text-sm text-muted-foreground">Shelfmark could not start. Check your connection and try again.</p>
					</div>
				</div>
				<Button class="w-full" onclick={() => location.reload()}>Try again</Button>
			</div>
		</div>
	{/if}
</Tooltip.Provider>
<Toaster position="bottom-right" mobileOffset={{ bottom: 72 }} closeButton />
