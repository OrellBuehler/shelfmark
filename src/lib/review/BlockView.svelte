<script lang="ts">
	import Trash from "@lucide/svelte/icons/trash";
	import type { Inline, ReviewBlock, ReviewFigure } from "#lib/api";
	import { Button } from "#lib/components/ui/button";
	import { Input } from "#lib/components/ui/input";
	import { cn } from "#lib/utils.js";
	import { kindOf, type Item, type Review } from "./review.svelte";
	import RichText from "./RichText.svelte";
	import { rangeOf } from "./text";

	let { review, item }: { review: Review; item: Item } = $props();

	const block = $derived(item.block);
	const shape = $derived(block.shape);
	const kind = $derived(kindOf(shape));
	const heading = $derived(kind.startsWith("heading-"));
	const table = $derived(typeof shape === "object" && "table" in shape ? shape.table : null);
	const pictures = $derived(typeof shape === "object" && "pictures" in shape ? shape.pictures : null);
	const mark = $derived(kind === "bullet" ? "•" : typeof shape === "object" && "numbered" in shape ? `${shape.numbered}.` : null);
	const selected = $derived(review.selected === item.key);
	const colors = $derived(review.data!.colors);
	const caret = $derived(review.caret?.key === item.key ? review.caret : null);
	const unclear = $derived(review.spotKey === item.key && !review.active?.done ? review.active!.text : "");

	const sizes: Record<string, string> = {
		"heading-1": "text-2xl font-bold",
		"heading-2": "text-xl font-semibold",
		"heading-3": "text-lg font-semibold",
		"heading-4": "font-semibold",
		code: "font-mono text-sm"
	};

	let root: HTMLElement;

	$effect(() => {
		if (selected && !root.contains(document.activeElement)) root.scrollIntoView({ block: "nearest" });
	});

	$effect(() => {
		void block;
		const range = unclear && "highlights" in CSS ? rangeOf(root, unclear) : null;
		if (!range) return;
		const highlight = new Highlight(range);
		CSS.highlights.set("unclear", highlight);
		return () => {
			if (CSS.highlights.get("unclear") === highlight) CSS.highlights.delete("unclear");
		};
	});

	function select() {
		review.selected = item.key;
	}

	function writeCell(row: number, column: number, text: Inline[]) {
		const change = ({ shape, ...rest }: ReviewBlock) => {
			if (typeof shape !== "object" || !("table" in shape)) return { shape, ...rest };
			const rows = shape.table.rows.with(row, shape.table.rows[row].with(column, text));
			return { ...rest, shape: { table: { ...shape.table, rows } } };
		};
		review.edit(item.key, change, true);
	}

	function setFigures(change: (figures: ReviewFigure[]) => ReviewFigure[], typing = false) {
		review.edit(
			item.key,
			(block) => (typeof block.shape === "object" && "pictures" in block.shape ? { ...block, shape: { pictures: change(block.shape.pictures) } } : block),
			typing
		);
	}

	const setFigure = (at: number, change: Partial<ReviewFigure>) => setFigures((all) => all.with(at, { ...all[at], ...change }), true);
</script>

<div
	bind:this={root}
	role="presentation"
	class={cn(
		"rounded-md px-3 py-1.5 ring-1 ring-transparent transition-shadow",
		block.boxed && "bg-card ring-border",
		selected ? "ring-2 ring-primary/60" : "hover:ring-border"
	)}
	onpointerdown={select}
>
	{#if table}
		<div class="overflow-x-auto">
			<table class="w-full border-collapse text-sm">
				<tbody>
					{#each table.rows as row, y (y)}
						<tr>
							{#each row as cell, x (x)}
								<td class={cn("border px-2 py-1 align-top", table.header && y === 0 && "bg-muted font-semibold")}>
									<RichText text={cell} {colors} label="Row {y + 1}, column {x + 1}" onselect={select} onwrite={(text) => writeCell(y, x, text)} />
								</td>
							{/each}
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	{:else if pictures}
		<div class="flex flex-wrap items-start gap-4 py-1">
			{#each pictures as figure, at (figure.picture)}
				<figure class="flex min-w-40 flex-1 flex-col gap-2">
					<div class="relative self-center">
						<img src={review.pictureUrl(figure.picture)} alt={figure.alt} class="max-h-64 rounded-sm" draggable="false" />
						{#if pictures.length > 1}
							<Button
								variant="secondary"
								size="icon-xs"
								class="absolute top-1 right-1 shadow-sm"
								aria-label="Delete picture"
								title="Delete picture"
								onclick={() => setFigures((all) => all.toSpliced(at, 1))}
							>
								<Trash />
							</Button>
						{/if}
					</div>
					<RichText
						text={figure.caption}
						{colors}
						label="Caption"
						placeholder="Caption"
						class="text-center text-sm text-muted-foreground"
						onselect={select}
						onwrite={(caption) => setFigure(at, { caption })}
					/>
					{#if selected}
						<Input
							value={figure.alt}
							class="h-8 text-xs"
							aria-label="Description for screen readers"
							placeholder="Description"
							oninput={(e) => setFigure(at, { alt: e.currentTarget.value })}
						/>
					{/if}
				</figure>
			{/each}
		</div>
	{:else}
		<div class={cn("flex gap-2 leading-relaxed", sizes[kind], block.large && !heading && "text-lg")}>
			{#if mark}<span class="min-w-5 shrink-0 text-right text-muted-foreground tabular-nums">{mark}</span>{/if}
			<RichText
				text={block.text}
				{colors}
				{caret}
				label="Text"
				placeholder="Type the text from the page"
				unstyled={heading}
				lines={kind === "code"}
				class="flex-1"
				onselect={select}
				onwrite={(text) => review.write(item.key, text)}
				onsplit={kind === "code" ? undefined : (before, after) => review.split(item.key, before, after)}
				onmerge={() => review.merge(item.key)}
			/>
		</div>
	{/if}
</div>

<style>
	:global(::highlight(unclear)) {
		background-color: color-mix(in oklab, var(--ribbon) 30%, transparent);
	}
</style>
