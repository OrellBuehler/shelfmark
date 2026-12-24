<script lang="ts">
	import ChevronLeft from "@lucide/svelte/icons/chevron-left";
	import ChevronRight from "@lucide/svelte/icons/chevron-right";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import ZoomIn from "@lucide/svelte/icons/zoom-in";
	import ZoomOut from "@lucide/svelte/icons/zoom-out";
	import type { PageRect } from "#lib/api";
	import ToolButton from "#lib/reader/ToolButton.svelte";
	import { cn } from "#lib/utils.js";
	import { rectOn, type Review } from "./review.svelte";

	let { review }: { review: Review } = $props();

	const ZOOMS = [1, 1.5, 2, 3];

	let zoom = $state(0);
	let ratio = $state(0.7);
	let shown = $state("");
	let failed = $state("");
	let frame: HTMLElement;

	const src = $derived(review.pageUrl(review.page));
	const pages = $derived(review.data!.pages);
	const blocks = $derived(
		review.visible.flatMap((item) => {
			const rect = rectOn(item.block, review.page)!;
			return rect[2] > rect[0] ? [{ key: item.key, rect }] : [];
		})
	);
	const spots = $derived(review.spots.flatMap((spot, at) => (spot.page === review.page && (!spot.done || at === review.spot) ? [{ ...spot, at }] : [])));
	const focus = $derived(review.active?.rect ?? blocks.find((block) => block.key === review.selected)?.rect ?? null);

	const place = ([x0, y0, x1, y1]: PageRect) => `left:${x0 * 100}%;top:${y0 * 100}%;width:${(x1 - x0) * 100}%;height:${(y1 - y0) * 100}%`;

	$effect(() => {
		const scale = ZOOMS[zoom];
		if (!focus || scale === 1 || shown !== src) return;
		const page = frame.firstElementChild as HTMLElement;
		const middle = (from: number, to: number, size: number, room: number) => Math.min((from + to) / 2 * size - room / 2, from * size - 16);
		frame.scrollTo({
			left: middle(focus[0], focus[2], page.offsetWidth, frame.clientWidth),
			top: middle(focus[1], focus[3], page.offsetHeight, frame.clientHeight)
		});
	});

	async function onload(e: Event) {
		const image = e.currentTarget as HTMLImageElement;
		const loaded = src;
		await image.decode().catch(() => {});
		if (loaded !== src) return;
		ratio = image.naturalWidth / image.naturalHeight;
		shown = src;
		const next = review.spots.find((spot) => !spot.done && spot.page > review.page)?.page ?? review.page + 1;
		if (next < pages) new Image().src = review.pageUrl(next);
	}
</script>

<div class="relative flex h-full flex-col bg-sidebar">
	<div bind:this={frame} class="frame thin-scroll grid min-h-0 flex-1 overflow-auto">
		<div class="page relative m-auto bg-white shadow-md" style:--ratio={ratio} style:--zoom={ZOOMS[zoom]}>
			{#key src}
				<img {src} alt="Page {review.page + 1} of the PDF" class="size-full" draggable="false" {onload} onerror={() => (failed = src)} />
			{/key}
			{#if shown === src}
				{#each blocks as block (block.key)}
					<button
						type="button"
						tabindex="-1"
						aria-label="Select this text"
						class={cn(
							"absolute rounded-xs outline-1 outline-offset-2 outline-transparent hover:outline-primary/50",
							review.selected === block.key && "outline-2 outline-primary/70"
						)}
						style={place(block.rect)}
						onclick={() => (review.selected = block.key)}
					></button>
				{/each}
				{#each spots as spot (spot.at)}
					<button
						type="button"
						tabindex="-1"
						aria-label="Show this spot"
						class={cn(
							"absolute rounded-xs outline-2 outline-offset-2 outline-ribbon/50 outline-dashed hover:outline-ribbon",
							review.spot === spot.at && "bg-ribbon/10 outline-ribbon outline-solid"
						)}
						style={place(spot.rect)}
						onclick={() => review.goTo(spot.at)}
					></button>
				{/each}
			{:else if failed === src}
				<p class="absolute inset-0 grid place-items-center p-6 text-center text-sm text-neutral-600">Could not show this page.</p>
			{:else}
				<div class="absolute inset-0 grid place-items-center"><LoaderCircle class="size-6 animate-spin text-neutral-400" /></div>
			{/if}
		</div>
	</div>
	<div class="flex items-center justify-center gap-1 border-t bg-background px-2 py-1">
		<ToolButton label="Previous page" shortcut="Page Up" disabled={review.page === 0} onclick={() => review.turn(review.page - 1)}><ChevronLeft /></ToolButton>
		<span class="min-w-28 text-center text-xs text-muted-foreground tabular-nums">Page {review.page + 1} of {pages}</span>
		<ToolButton label="Next page" shortcut="Page Down" disabled={review.page === pages - 1} onclick={() => review.turn(review.page + 1)}><ChevronRight /></ToolButton>
		<span class="mx-1 h-5 w-px bg-border"></span>
		<ToolButton label="Zoom out" disabled={zoom === 0} onclick={() => zoom--}><ZoomOut /></ToolButton>
		<ToolButton label="Zoom in" disabled={zoom === ZOOMS.length - 1} onclick={() => zoom++}><ZoomIn /></ToolButton>
	</div>
</div>

<style>
	.frame {
		container-type: size;
	}
	.page {
		width: calc(min(100cqw - 2rem, (100cqh - 2rem) * var(--ratio)) * var(--zoom));
		aspect-ratio: var(--ratio);
	}
</style>
