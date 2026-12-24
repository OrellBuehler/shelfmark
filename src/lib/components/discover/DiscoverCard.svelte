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
		"group/card flex flex-col rounded-xl p-1.5 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring",
		className
	)}
	onclick={() => discover.select(selected ? null : item)}
>
	<div
		class={cn(
			"relative rounded-lg shadow-md transition-shadow duration-150 group-hover/card:shadow-lg",
			selected && "ring-3 ring-primary ring-offset-3 ring-offset-background"
		)}
	>
		<RemoteCover {item} class="rounded-lg" />
		{#if item.owned !== null}
			<span class={cn(badge, "top-1.5 right-1.5 bg-primary text-primary-foreground")} title="In your library"><Check /></span>
		{:else if item.mark === "want"}
			<span class={cn(badge, "top-1.5 right-1.5 bg-ribbon text-background")} title="On your wishlist"><Bookmark /></span>
		{/if}
		{#if item.gutenbergId !== null && item.owned === null}
			<span class="pointer-events-none absolute right-1.5 bottom-1.5 rounded-full bg-primary px-2 py-0.5 text-[11px] leading-4 font-medium text-primary-foreground shadow-sm">
				Free
			</span>
		{/if}
		{#if item.kind === "audiobook" && lib.scope === "all"}
			<span class={cn(badge, "bottom-1.5 left-1.5 bg-black/65 text-white backdrop-blur-sm")} title="Audiobook"><Headphones /></span>
		{/if}
	</div>
	<div class="mt-2.5 min-w-0">
		<div class="truncate text-sm leading-tight font-semibold" title={item.title}>{item.title}</div>
		<div class="mt-0.5 truncate text-[13px] text-muted-foreground">{item.authors.join(", ") || "Unknown"}</div>
	</div>
</button>
