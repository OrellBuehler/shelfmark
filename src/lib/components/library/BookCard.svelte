<script lang="ts">
	import type { BookSummary } from "#lib/api";
	import { phone } from "#lib/phone";
	import { lib } from "#lib/stores/library.svelte";
	import { cn } from "#lib/utils";
	import AudioBadge from "./AudioBadge.svelte";
	import Cover from "./Cover.svelte";

	let {
		book,
		index,
		width,
		showIndex
	}: { book: BookSummary; index: number; width: number; showIndex: boolean } = $props();

	const selected = $derived(lib.selected.has(book.id));
	const progress = $derived(lib.progress[book.id] ?? 0);

	function onclick(e: MouseEvent) {
		if (phone.current) lib.showDetails(index);
		else lib.selectIndex(index, { shift: e.shiftKey, toggle: e.ctrlKey || e.metaKey });
	}
</script>

<button
	type="button"
	tabindex="-1"
	data-book-id={book.id}
	role="option"
	aria-selected={selected}
	class="group/card flex w-full flex-col p-1.5 text-left outline-none"
	{onclick}
	ondblclick={() => lib.openEntry(book)}
>
	<div
		class={cn(
			"relative w-full rounded-lg shadow-md transition-shadow duration-150 group-hover/card:shadow-lg",
			selected && "ring-3 ring-primary ring-offset-3 ring-offset-background"
		)}
	>
		<Cover {book} width={Math.ceil(width * 2)} class="rounded-lg" />
		{#if showIndex && book.series}
			<span class="absolute top-2 left-2 rounded-md bg-black/65 px-1.5 py-1 text-[11px] leading-none font-semibold text-white tabular-nums backdrop-blur-sm">
				#{book.seriesIndex}
			</span>
		{/if}
		{#if book.audio || progress > 0}
			<div class="pointer-events-none absolute inset-x-2 bottom-2 flex items-center gap-2">
				{#if progress > 0}
					<div class="h-1.5 flex-1 overflow-hidden rounded-full bg-black/60">
						<div class="h-full rounded-full bg-white" style="width:{Math.round(progress * 100)}%"></div>
					</div>
				{/if}
				<AudioBadge {book} overlay class="ml-auto size-7 [&>svg]:size-4" />
			</div>
		{/if}
	</div>
	<div class="mt-2.5 w-full min-w-0">
		<div class="truncate text-sm leading-tight font-semibold" title={book.title}>{book.title}</div>
		<div class="mt-0.5 truncate text-[13px] text-muted-foreground">{book.authors.join(", ") || "Unknown"}</div>
	</div>
</button>
