<script lang="ts">
	import { untrack } from "svelte";
	import { createVirtualizer } from "@tanstack/svelte-virtual";
	import { isAudioEntry } from "#lib/api";
	import { formatDuration } from "#lib/format";
	import { lib } from "#lib/stores/library.svelte";
	import { cn } from "#lib/utils";
	import AudioBadge from "./AudioBadge.svelte";
	import Cover from "./Cover.svelte";

	const ROW = 76;

	let el = $state<HTMLDivElement | null>(null);

	const virtualizer = createVirtualizer<HTMLDivElement, HTMLDivElement>({
		count: 0,
		getScrollElement: () => el,
		estimateSize: () => ROW,
		overscan: 6,
		paddingEnd: 12
	});

	$effect(() => {
		const count = lib.books.length;
		const scroller = el;
		untrack(() => {
			if (!scroller) return;
			$virtualizer.setOptions({ count, getScrollElement: () => scroller });
			$virtualizer.measure();
		});
	});

	$effect(() => {
		lib.cols = 1;
		const scroller = el;
		if (!scroller) return;
		scroller.scrollTop = lib.scrollTops.table;
		lib.scrollTo = (i) => $virtualizer.scrollToIndex(i, { align: "auto" });
		return () => {
			lib.scrollTo = null;
		};
	});

	function onscroll() {
		if (el) lib.scrollTops.table = el.scrollTop;
	}
</script>

<div bind:this={el} {onscroll} role="listbox" tabindex="-1" aria-multiselectable="true" aria-label="Books" class="thin-scroll size-full overflow-y-auto outline-none">
	<div class="relative" style="height:{$virtualizer.getTotalSize()}px">
		{#each $virtualizer.getVirtualItems() as row (row.key)}
			{@const book = lib.books[row.index]}
			{#if book}
				{@const selected = lib.selected.has(book.id)}
				{@const progress = lib.progress[book.id] ?? 0}
				<button
					type="button"
					tabindex="-1"
					role="option"
					aria-selected={selected}
					data-book-id={book.id}
					class={cn("absolute top-0 left-0 flex w-full items-center gap-3 border-b border-border/50 px-3 text-left outline-none", selected ? "bg-brand/15" : "active:bg-accent/60")}
					style="height:{ROW}px;transform:translateY({row.start}px)"
					onclick={() => lib.showDetails(row.index)}
				>
					<div class="w-10 shrink-0"><Cover {book} width={120} /></div>
					<div class="min-w-0 flex-1">
						<div class="flex items-center gap-1.5">
							<AudioBadge {book} class="size-[18px] shrink-0 [&>svg]:size-3" />
							<span class="truncate text-sm font-medium">{book.title}</span>
						</div>
						<div class="mt-0.5 truncate text-xs text-muted-foreground">{book.authors.join(", ") || "Unknown"}</div>
						{#if book.series}<div class="mt-0.5 truncate text-xs text-muted-foreground">{book.series} #{book.seriesIndex}</div>{/if}
					</div>
					<div class="flex shrink-0 flex-col items-end gap-1 text-xs text-muted-foreground tabular-nums">
						{#if isAudioEntry(book) && book.audio}
							<span>{formatDuration(book.audio.durationMs)}</span>
						{:else}
							<span class="uppercase">{book.formats.slice(0, 2).join(" ")}</span>
						{/if}
						{#if progress > 0}<span>{Math.round(progress * 100)}%</span>{/if}
					</div>
				</button>
			{/if}
		{/each}
	</div>
</div>
