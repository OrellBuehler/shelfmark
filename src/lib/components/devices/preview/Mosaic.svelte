<script lang="ts">
	import Star from "@lucide/svelte/icons/star";
	import Badge from "./Badge.svelte";
	import Counts from "./Counts.svelte";
	import Cover, { coverOf } from "./Cover.svelte";
	import { textWidth, wrappedLines } from "./fonts";
	import Glyph from "./Glyph.svelte";
	import { opened, titleOf, type Entry, type Item, type Screen } from "./model";

	let {
		screen,
		entries,
		columns,
		rows,
		night,
		progress
	}: { screen: Screen; entries: Entry[]; columns: number; rows: number; night: boolean; progress: boolean } = $props();

	const p = (v: number) => Math.round((v * screen.scale) / 2.06);
	const margin = $derived(p(21));
	const width = $derived(Math.floor((screen.width - (columns + 1) * margin) / columns));
	const height = $derived(Math.floor((screen.height - p(162) - p(93) - (rows + 1) * margin) / rows));
	const mark = $derived(Math.floor(Math.min(width, height) / 8));

	const bold = $derived(p(42));

	interface Text {
		text: string;
		size: number;
		line: number;
		across: number;
	}

	function shrunk(name: string) {
		const room = width - 2 * p(11) - 2 * p(21);
		let size = bold;
		while (size > p(21) && name.split(/\s+/).some((word) => textWidth(word, size, 700) > room)) size -= p(2);
		return size;
	}

	function fake(item: Item) {
		const outer = Math.floor((width * 7) / 8);
		const inner = outer - 2 * p(2);
		const room = Math.floor((inner * 7) / 8);
		const full = height - 2 * p(2);
		const title = item.title;
		const texts = [
			{ text: title ? (item.authors?.split(", ").join("\n") ?? "") : "", units: 20, least: 6 },
			{ text: titleOf(item), units: 24, least: 10 },
			{ text: title ? item.base : "", units: 10, least: 8 }
		];
		let sized: Text[] = [];
		let free = 0;
		for (let less = 0; less <= 20; less += 5) {
			let used = (texts[0].text ? p(11) : 0) + (texts[2].text ? p(11) : 0);
			let split = false;
			sized = texts.map((t, i) => {
				const size = Math.ceil(Math.max(t.units - less, t.least) * screen.scale);
				const line = Math.round(size * 1.3);
				const across = i === 2 ? inner - 2 * mark : room;
				if (t.text) used += wrappedLines(t.text, across, size) * line;
				if (i < 2 && t.text.split(/[\s-]+/).some((word) => textWidth(word, size) > room)) split = true;
				return { text: t.text, size, line, across };
			});
			free = full - used;
			if (!split && free > 0.2 * full) break;
		}
		return { width: outer, gap: Math.max(0, Math.floor(free / 2)), texts: sized };
	}
</script>

{#snippet block(t: Text)}
	{#if t.text}
		<div class="mx-auto text-center wrap-anywhere whitespace-pre-line" style="width:{t.across}px;font-size:{t.size}px;line-height:{t.line}px">{t.text}</div>
	{/if}
{/snippet}

{#snippet corners(entry: Entry, boxWidth: number, boxHeight: number)}
	{#if entry.starred}
		<span class="absolute flex items-center justify-center bg-[#aaa]" style="width:{mark - p(2)}px;height:{mark - p(2)}px;right:{p(2)}px;top:{p(2)}px">
			<Star size={(mark - p(2)) * 1.05} fill="#fff" color="#000" strokeWidth={p(3)} absoluteStrokeWidth />
		</span>
	{/if}
	{#if entry.item && opened(entry.item)}
		{@const status = entry.item.status}
		<Badge {status} size={mark} />
		{#if progress && status !== "complete"}
			<div class="absolute border-black bg-white" style="left:{p(15)}px;width:{boxWidth - p(78)}px;top:{boxHeight - p(33)}px;height:{p(17)}px;border-width:{p(3)}px;padding:{p(3)}px">
				<div class="h-full" style="width:{(entry.item.fraction ?? 0) * 100}%;background:{status === 'abandoned' ? '#666' : '#000'}"></div>
			</div>
		{/if}
	{/if}
{/snippet}

{#each entries as entry, i (entry.key)}
	{@const x = margin + (i % columns) * (width + margin)}
	{@const y = p(162) + margin + Math.floor(i / columns) * (height + margin)}
	<div class="absolute flex items-center justify-center" style="left:{x}px;top:{y}px;width:{width}px;height:{height}px">
		{#if entry.kind === "file" && entry.item}
			{@const item = entry.item}
			<Cover
				src={item.bookId === null ? null : coverOf(item.bookId, titleOf(item), item.authors ?? "", 400)}
				width={width - 2 * p(2)}
				height={height - 2 * p(2)}
				border={p(2)}
				{night}
			>
				{#snippet fallback()}
					{@const card = fake(item)}
					<div class="relative flex shrink-0 flex-col overflow-hidden border-black bg-white" style="width:{card.width}px;height:{height}px;border-width:{p(2)}px">
						{#if card.texts[0].text}<div class="shrink-0" style="height:{p(11)}px"></div>{/if}
						{@render block(card.texts[0])}
						<div class="shrink-0" style="height:{card.gap}px"></div>
						{@render block(card.texts[1])}
						<div class="shrink-0" style="height:{card.gap}px"></div>
						{@render block(card.texts[2])}
					</div>
					<div class="absolute" style="left:{Math.floor((width - card.width) / 2)}px;top:0;width:{card.width}px;height:{height}px">
						{@render corners(entry, card.width, height)}
					</div>
				{/snippet}
				{#snippet marks(boxWidth: number, boxHeight: number)}
					{@render corners(entry, boxWidth, boxHeight)}
				{/snippet}
			</Cover>
		{:else}
			<div class="relative flex flex-col items-center justify-center border-black text-center font-bold" style="width:{width - 2 * p(11)}px;height:{height - 2 * p(11)}px;border-width:{p(5)}px;border-radius:{p(21)}px">
				{#if entry.kind === "up"}
					<div class="flex items-center whitespace-pre" style="font-size:{bold}px">
						<Glyph name="up" width={p(30)} style="margin-right:{p(6)}px" /> ..
					</div>
				{:else}
					{@const size = shrunk(entry.name)}
					<div class="px-[4%] wrap-anywhere" style="font-size:{size}px;line-height:{Math.round(size * 1.3)}px">{entry.name}</div>
					<div class="absolute inset-x-0 flex justify-center font-normal" style="bottom:{p(10)}px">
						<Counts folders={entry.folders} files={entry.files} size={p(31)} />
					</div>
				{/if}
			</div>
		{/if}
	</div>
{/each}
