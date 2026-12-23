<script lang="ts">
	import type { Look } from "#lib/look";
	import Badge from "./Badge.svelte";
	import Counts from "./Counts.svelte";
	import Cover, { coverOf } from "./Cover.svelte";
	import { textWidth, wrappedLines } from "./fonts";
	import Glyph from "./Glyph.svelte";
	import { extension, mandatory, opened, progressLine, stem, titleOf, type Entry, type Screen } from "./model";

	let {
		screen,
		entries,
		perpage,
		view,
		night,
		sort,
		clock12,
		look
	}: {
		screen: Screen;
		entries: Entry[];
		perpage: number;
		view: string;
		night: boolean;
		sort: string;
		clock12: boolean;
		look: Look | null | undefined;
	} = $props();

	const p = (v: number) => Math.round((v * screen.scale) / 2.06);
	const units = (n: number) => Math.ceil(n * screen.scale);
	const height = $derived(Math.floor((screen.height - p(162) - p(93) - p(2)) / perpage) - p(2));
	const cell = $derived(height - p(2));
	const pictures = $derived(view !== "list_only_meta");
	const left = $derived(pictures ? cell + p(11) : p(21));
	const nominal = (n: number, most: number) => Math.min(Math.floor((n * cell) / 64 / screen.scale), most);
	const info = $derived(units(nominal(14, 18)));
	const names = $derived(view === "list_image_filename");

	const block = (lines: number, size: number) => lines * Math.round(size * 1.3) + Math.max(0, Math.ceil(size * 1.362) - Math.round(size * 1.3));

	function row(entry: Entry) {
		const item = entry.item!;
		const star = entry.starred ? "☆ " : "";
		const pages = look?.book && look.book.id !== null && look.book.id === item.bookId ? look.book.pages : null;
		const side = [`${extension(item.base)}  ${star}${mandatory(entry, sort, clock12)}`, progressLine(item, pages)];
		const sideWidth = Math.max(...side.map((line) => textWidth(line, info)));
		const room = screen.width - left - p(21) - sideWidth - p(32);
		const title = names ? stem(item.base) : titleOf(item);
		const authors = names ? "" : (item.authors?.split(", ").join("\n") ?? "");
		let big = nominal(20, 24);
		let small = nominal(18, 22);
		for (;;) {
			const top = block(wrappedLines(title, room, units(big), 700), units(big));
			const bottom = authors ? block(wrappedLines(authors, room, units(small)), units(small)) : 0;
			if (top + bottom <= cell || (big <= 12 && small <= 10))
				return { side, room, title, authors, big: units(big), small: units(small), top: Math.ceil((height - top - bottom) / 2), first: top };
			big = Math.max(big - 2, 12);
			small = Math.max(small - 2, 10);
		}
	}
</script>

<div class="absolute inset-x-0 bg-[#888]" style="top:{p(162)}px;height:{p(2)}px"></div>

{#each entries as entry, i (entry.key)}
	<div class="absolute inset-x-0" style="top:{p(164) + i * (height + p(2))}px;height:{height}px">
		{#if entry.kind === "up"}
			<div class="flex h-full items-center font-bold whitespace-pre" style="padding-left:{p(27)}px;font-size:{p(42)}px">
				<Glyph name="up" width={p(30)} style="margin-right:{p(8)}px" /> ../
			</div>
		{:else if entry.kind === "folder"}
			<div class="flex h-full items-center justify-between font-bold" style="padding:0 {p(21)}px;font-size:{p(42)}px;gap:{p(21)}px">
				<span class="truncate">{entry.name}/</span>
				<span class="shrink-0 font-normal" style="margin-bottom:{p(6)}px"><Counts folders={entry.folders} files={entry.files} size={p(29)} /></span>
			</div>
		{:else if entry.item}
			{@const item = entry.item}
			{@const text = row(entry)}
			{#if pictures}
				<div class="absolute left-0 flex items-center justify-center" style="top:{Math.floor((height - cell) / 2)}px;width:{cell}px;height:{cell}px">
					<Cover
						src={item.bookId === null ? null : coverOf(item.bookId, titleOf(item), item.authors ?? "", 240)}
						width={cell - 2 * p(2)}
						height={cell - 2 * p(2)}
						border={p(2)}
						{night}
					>
						{#snippet fallback()}
							<div class="flex items-center justify-center border-black" style="width:{Math.floor(cell * 0.6)}px;height:{cell}px;border-width:{p(2)}px">
								<Glyph name="scan" width={p(42)} />
							</div>
						{/snippet}
					</Cover>
				</div>
			{/if}
			<div class="absolute wrap-anywhere" style="left:{left}px;top:{text.top}px;width:{text.room}px">
				<div class="font-bold whitespace-pre-line" style="height:{text.first}px;font-size:{text.big}px;line-height:{Math.round(text.big * 1.3)}px">{text.title}</div>
				{#if text.authors}
					<div class="whitespace-pre-line" style="font-size:{text.small}px;line-height:{Math.round(text.small * 1.3)}px">{text.authors}</div>
				{/if}
			</div>
			<div class="absolute top-0 flex h-full flex-col items-end justify-center whitespace-pre" style="right:{p(21)}px;font-size:{info}px">
				{#each text.side as line, n (n)}
					<div style="height:{p(50)}px;line-height:{p(50)}px">{line}</div>
				{/each}
			</div>
			{#if opened(item)}
				<Badge status={item.status} size={p(22)} />
			{/if}
		{/if}
	</div>
	<div class="absolute inset-x-0 bg-[#888]" style="top:{p(164) + i * (height + p(2)) + height}px;height:{p(2)}px"></div>
{/each}
