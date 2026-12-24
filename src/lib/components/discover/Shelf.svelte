<script lang="ts">
	import ChevronLeft from "@lucide/svelte/icons/chevron-left";
	import ChevronRight from "@lucide/svelte/icons/chevron-right";
	import type { ShelfInfo } from "#lib/api";
	import { Button } from "#lib/components/ui/button";
	import { discover } from "#lib/stores/discover.svelte";
	import { cn } from "#lib/utils";
	import DiscoverCard from "./DiscoverCard.svelte";

	let { shelf }: { shelf: ShelfInfo } = $props();

	let section = $state<HTMLElement>();
	let row = $state<HTMLElement>();
	let visible = $state(false);
	let atStart = $state(true);
	let atEnd = $state(true);

	const current = $derived(discover.shelfState[shelf.id]);
	const items = $derived(current?.status === "ready" ? current.items : []);
	const spent = $derived(shelf.group === "forYou" && current?.status === "ready" && !items.length);

	$effect(() => {
		if (!section) return;
		const seen = new IntersectionObserver(([entry]) => (visible ||= entry.isIntersecting), { rootMargin: "200px" });
		seen.observe(section);
		return () => seen.disconnect();
	});

	$effect(() => {
		if (visible && !current) void discover.loadShelf(shelf.id);
	});

	function measure() {
		if (!row) return;
		atStart = row.scrollLeft <= 1;
		atEnd = row.scrollLeft + row.clientWidth >= row.scrollWidth - 1;
	}

	$effect(() => {
		void items.length;
		if (!row) return;
		measure();
		const resized = new ResizeObserver(measure);
		resized.observe(row);
		return () => resized.disconnect();
	});

	function page(direction: 1 | -1) {
		row?.scrollBy({ left: direction * row.clientWidth * 0.85, behavior: "smooth" });
	}
</script>

<section bind:this={section} aria-label={shelf.title} class={cn(spent && "hidden")}>
	<div class="flex items-end gap-3 px-5 phone:px-4">
		<div class="min-w-0 flex-1">
			<h2 class="truncate text-lg leading-tight font-bold tracking-tight">{shelf.title}</h2>
			{#if shelf.reason}<p class="mt-0.5 truncate text-xs text-muted-foreground">{shelf.reason}</p>{/if}
		</div>
		{#if items.length}
			<div class="flex shrink-0 gap-1 pointer-coarse:hidden">
				<Button variant="outline" size="icon-xs" aria-label="Scroll back" disabled={atStart} onclick={() => page(-1)}><ChevronLeft /></Button>
				<Button variant="outline" size="icon-xs" aria-label="Scroll forward" disabled={atEnd} onclick={() => page(1)}><ChevronRight /></Button>
			</div>
		{/if}
	</div>

	{#if !current || current.status === "loading"}
		<div class="mt-2 flex gap-1 overflow-hidden px-3.5 phone:px-2.5" aria-hidden="true">
			{#each { length: 12 } as _, i (i)}
				<div class="w-[8.75rem] shrink-0 p-1.5">
					<div class="aspect-[2/3] animate-pulse rounded-lg bg-muted"></div>
					<div class="mt-2 h-3 w-4/5 animate-pulse rounded bg-muted"></div>
					<div class="mt-1.5 h-2.5 w-1/2 animate-pulse rounded bg-muted"></div>
				</div>
			{/each}
		</div>
	{:else if current.status === "error"}
		<div class="mx-5 mt-3 phone:mx-4 flex items-center gap-3 rounded-xl border border-dashed px-4 py-5 text-sm text-muted-foreground">
			<span class="min-w-0 flex-1">This list could not be loaded. {current.message}</span>
			<Button variant="outline" size="sm" onclick={() => discover.loadShelf(shelf.id, true)}>Try again</Button>
		</div>
	{:else if !items.length}
		<p class="mx-5 mt-3 phone:mx-4 rounded-xl border border-dashed px-4 py-5 text-sm text-muted-foreground">
			Nothing new here. Everything on this list is already in your library or hidden.
		</p>
	{:else}
		<div
			bind:this={row}
			class="mt-2 flex snap-x scroll-px-3.5 gap-1 overflow-x-auto px-3.5 pb-1 phone:scroll-px-2.5 phone:px-2.5 [scrollbar-width:none]"
			onscroll={measure}
		>
			{#each items as item (item.key)}
				<DiscoverCard {item} class="w-[8.75rem] shrink-0 snap-start" />
			{/each}
		</div>
	{/if}
</section>
