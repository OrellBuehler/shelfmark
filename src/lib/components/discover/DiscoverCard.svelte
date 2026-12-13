<script lang="ts">
	import Bookmark from "@lucide/svelte/icons/bookmark";
	import Check from "@lucide/svelte/icons/check";
	import Headphones from "@lucide/svelte/icons/headphones";
	import type { DiscoverItem } from "#lib/api";
	import { discover } from "#lib/stores/discover.svelte";
	import { lib } from "#lib/stores/library.svelte";
	import { cn } from "#lib/utils";
	import RemoteCover from "./RemoteCover.svelte";

	let { item, class: className }: { item: DiscoverItem; class?: string } = $props();

	const selected = $derived(discover.selected?.key === item.key);
	const badge = "pointer-events-none absolute flex size-6 items-center justify-center rounded-full shadow-sm [&>svg]:size-3.5";
</script>

<button
	type="button"
	aria-pressed={selected}
	class={cn(
		"group/card flex flex-col rounded-lg p-1.5 text-left outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring",
		selected ? "bg-brand/20 dark:bg-brand/15" : "hover:bg-accent/70",
		className
	)}
	onclick={() => discover.select(selected ? null : item)}
>
	<div
		class={cn(
			"relative rounded-[4px] shadow-sm transition-shadow duration-150 group-hover/card:shadow-md",
			selected && "ring-2 ring-brand ring-offset-2 ring-offset-background"
		)}
	>
		<RemoteCover {item} />
		{#if item.owned !== null}
			<span class={cn(badge, "top-1.5 right-1.5 bg-emerald-600 text-white")} title="In your library"><Check /></span>
		{:else if item.mark === "want"}
			<span class={cn(badge, "top-1.5 right-1.5 bg-brand text-brand-foreground")} title="On your wishlist"><Bookmark /></span>
		{/if}
		{#if item.gutenbergId !== null && item.owned === null}
			<span class="pointer-events-none absolute right-1.5 bottom-1.5 rounded-full bg-emerald-600 px-2 py-0.5 text-[11px] leading-4 font-medium text-white shadow-sm">
				Free
			</span>
		{/if}
		{#if item.kind === "audiobook" && lib.scope === "all"}
			<span class={cn(badge, "bottom-1.5 left-1.5 bg-black/65 text-white backdrop-blur-sm")} title="Audiobook"><Headphones /></span>
		{/if}
	</div>
	<div class="mt-2 min-w-0 px-0.5">
		<div class="truncate text-[13px] leading-tight font-medium" title={item.title}>{item.title}</div>
		<div class="mt-0.5 truncate text-xs text-muted-foreground">{item.authors.join(", ") || "Unknown"}</div>
	</div>
</button>
