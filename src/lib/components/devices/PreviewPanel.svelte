<script lang="ts">
	import ChevronDown from "@lucide/svelte/icons/chevron-down";
	import { Button } from "#lib/components/ui/button";
	import * as Select from "#lib/components/ui/select";
	import type { KindleDevice } from "#lib/kindle";
	import type { DeviceLook, Shelf } from "#lib/look";
	import type { ReaderSettings, Wallpaper } from "#lib/profiles";
	import { cn } from "#lib/utils";
	import { approximatedFont, effective } from "./preview/model";
	import ScreenPreview, { collectionsMade, frontLight, type View } from "./ScreenPreview.svelte";
	import Segments from "./Segments.svelte";

	let {
		readers,
		target,
		view,
		facts,
		shelf,
		settings,
		wallpapers,
		adjusting,
		grouping,
		asked,
		open = $bindable(),
		ontarget,
		onview
	}: {
		readers: KindleDevice[];
		target: KindleDevice;
		view: View;
		facts: DeviceLook | null | undefined;
		shelf: Shelf | null;
		settings: ReaderSettings;
		wallpapers: Wallpaper[];
		adjusting: boolean;
		grouping: boolean;
		asked: boolean;
		open: boolean;
		ontarget: (id: number) => void;
		onview: (view: View) => void;
	} = $props();

	const LABELS: Record<View, string> = { sleep: "Sleep", browser: "Browser", page: "Page", collections: "Collections" };

	let drawn = $state<string[]>([]);

	const reported = $derived(facts ?? null);
	const made = $derived(collectionsMade(settings, reported, shelf));
	const views = $derived<View[]>(["sleep", "browser", "page", ...(made ? (["collections"] as const) : [])]);
	const shown = $derived(views.includes(view) ? view : "browser");
	const font = $derived(settings.reading?.font ?? reported?.look?.settings?.reading?.font);
	const lit = $derived(frontLight(settings, reported));
	const notes = $derived.by(() => {
		const found = [...drawn];
		const substitute = shown === "page" ? approximatedFont(font) : null;
		if (substitute) found.push(`${font} is drawn with ${substitute} here.`);
		if (grouping && !made && effective(reported?.look, settings).files.collections !== "none") {
			found.push("No two books on it share a series or tag, so no collections are made.");
		}
		if (adjusting) {
			const parts = [lit.light !== null ? `Front light ${lit.light} %` : "", lit.warmth !== null ? `warmth ${lit.warmth} %` : ""].filter(Boolean);
			if (parts.length) found.push(`${parts.join(", ")}.`);
		}
		if (facts && !facts.look) found.push(`Not reported yet: a generic 1236 × 1648 reader with KOReader's defaults${shelf?.files.length ? "" : " and sample books"}.`);
		if (facts === null) found.push("Its details could not be loaded: a generic reader is shown.");
		return found;
	});
</script>

<div class={cn("flex flex-col gap-2", open && "max-md:grid max-md:grid-cols-[auto_minmax(0,1fr)] max-md:grid-rows-[auto_auto_1fr] max-md:gap-x-3")}>
	<div class="flex min-h-8 flex-wrap items-center gap-x-2 gap-y-1">
		<h3 class="mr-auto text-[13px] font-semibold">Preview</h3>
		<Button size="icon-xs" variant="ghost" class={cn("md:hidden", !open && "order-last")} aria-expanded={open} aria-label="Show the preview" title={open ? "Hide" : "Show"} onclick={() => (open = !open)}>
			<ChevronDown class={cn("transition-transform", !open && "-rotate-90")} />
		</Button>
		{#if readers.length > 1}
			<Select.Root type="single" value={String(target.id)} onValueChange={(v) => ontarget(Number(v))}>
				<Select.Trigger class={cn("min-w-0 md:max-w-44", open ? "max-md:w-full" : "max-md:max-w-44")} size="sm" aria-label="Device to preview">
					<span class="min-w-0 truncate">{target.name}</span>
				</Select.Trigger>
				<Select.Content>
					{#each readers as d (d.id)}
						<Select.Item value={String(d.id)} label={d.name}>{d.name}</Select.Item>
					{/each}
				</Select.Content>
			</Select.Root>
		{:else}
			<span class={cn("min-w-0 truncate text-xs text-muted-foreground", open && "max-md:w-full")}>{target.name}</span>
		{/if}
	</div>

	<Segments
		label="Screen"
		class={cn("md:mx-auto max-md:w-full max-md:flex-col max-md:items-stretch max-md:*:text-left", !open && "max-md:hidden")}
		value={shown}
		options={views.map((v) => ({ value: v, label: LABELS[v] }))}
		onchange={(v) => onview(v as View)}
	/>

	<div
		class={cn(
			"mx-auto w-full max-md:col-start-1 max-md:row-span-3 max-md:row-start-1 max-md:w-[min(8rem,21dvh)] max-md:[@media(max-height:34rem)]:w-32 md:max-w-[min(100%,max(12rem,calc((100dvh-20rem)*0.68)))]",
			!open && "max-md:hidden"
		)}
	>
		<ScreenPreview view={shown} device={target.id} facts={reported} {shelf} {settings} {wallpapers} bind:notes={drawn} />
	</div>

	{#if notes.length}
		<div class={cn("space-y-1 text-[11px] text-muted-foreground [overflow-wrap:anywhere] max-md:col-span-2 md:text-center", !open && "max-md:hidden")}>
			{#each notes as note (note)}
				<p class={cn(asked && /wallpaper/i.test(note) && "md:hidden")}>{note}</p>
			{/each}
		</div>
	{/if}
</div>
