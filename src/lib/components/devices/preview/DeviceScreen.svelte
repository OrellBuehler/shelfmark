<script lang="ts" module>
	const pick = Math.random();
</script>

<script lang="ts">
	import { onMount, untrack } from "svelte";
	import type { DeviceLook, Shelf } from "#lib/look";
	import type { ReaderSettings, Wallpaper } from "#lib/profiles";
	import { cn } from "#lib/utils";
	import BrowserScreen from "./BrowserScreen.svelte";
	import CollectionsScreen from "./CollectionsScreen.svelte";
	import { loadFonts } from "./fonts";
	import { effective, screenNotes, screenOf, sleepParts } from "./model";
	import PageScreen from "./PageScreen.svelte";
	import SleepScreen from "./SleepScreen.svelte";

	let {
		view,
		device,
		facts,
		shelf,
		settings,
		wallpapers,
		notes = $bindable([]),
		class: className
	}: {
		view: "sleep" | "browser" | "page" | "collections";
		device: number | null;
		facts: DeviceLook | null;
		shelf: Shelf | null;
		settings: ReaderSettings;
		wallpapers: Wallpaper[];
		notes?: string[];
		class?: string;
	} = $props();

	const LABELS = { sleep: "sleep screen", browser: "file browser", page: "book page", collections: "collections" };

	const screen = $derived(screenOf(facts));
	const eff = $derived(effective(facts?.look, settings));
	const filter = $derived([screen.color ? "" : "grayscale(1)", eff.reading.night && view !== "sleep" ? "invert(1)" : ""].join(" ").trim());
	let box = $state<DOMRectReadOnly>();
	let ready = $state(false);
	let missing = $state(false);
	const parts = $derived(view === "sleep" ? sleepParts(facts, settings, wallpapers, pick) : null);
	const told = $derived(parts ? screenNotes(parts, missing) : []);

	$effect(() => {
		if (told.join("\n") !== untrack(() => notes).join("\n")) notes = told;
	});

	onMount(() => void loadFonts().then(() => (ready = true)));
</script>

<div
	class={cn("relative w-full overflow-hidden bg-white select-none", className)}
	style="aspect-ratio:{screen.width}/{screen.height}"
	bind:contentRect={box}
	role="img"
	aria-label="Preview of the {LABELS[view]}"
>
	{#if ready && box?.width}
		<div
			class="absolute top-0 left-0 origin-top-left overflow-hidden bg-white text-left font-normal tracking-normal text-black normal-case"
			style="width:{screen.width}px;height:{screen.height}px;transform:scale({(box.width + 0.4) / screen.width});filter:{filter || 'none'};font-family:'Noto Sans',sans-serif;font-feature-settings:normal;text-rendering:geometricPrecision;-webkit-font-smoothing:auto"
		>
			{#if parts}
				<SleepScreen {screen} {eff} {device} {facts} {shelf} {parts} shown={box.width} bind:missing />
			{:else if view === "page"}
				<PageScreen {screen} {eff} {facts} />
			{:else if view === "collections"}
				<CollectionsScreen {screen} {eff} {facts} {shelf} />
			{:else}
				<BrowserScreen {screen} {eff} {facts} {shelf} />
			{/if}
		</div>
	{/if}
</div>
