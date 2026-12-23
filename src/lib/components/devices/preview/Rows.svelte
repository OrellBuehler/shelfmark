<script lang="ts">
	import Counts from "./Counts.svelte";
	import Glyph from "./Glyph.svelte";
	import type { Screen } from "./model";

	interface Row {
		key: string;
		text: string;
		right?: string;
		bold?: boolean;
		up?: boolean;
		counts?: { folders: number; files: number };
	}

	let { screen, items, perpage }: { screen: Screen; items: Row[]; perpage: number } = $props();

	const p = (v: number) => Math.round((v * screen.scale) / 2.06);
	const height = $derived(Math.floor((screen.height - p(162) - p(93)) / perpage));
	const size = $derived(Math.ceil(Math.floor(24 - ((perpage - 6) / 18) * 10) * screen.scale));
	const small = $derived(Math.ceil(Math.floor(18 - (perpage - 6) / 3) * screen.scale));
</script>

{#each items as item, i (item.key)}
	<div class="absolute flex items-center justify-between" style="left:{p(31)}px;right:{p(31)}px;top:{p(162) + i * height}px;height:{height}px;gap:{p(11)}px;font-size:{size}px">
		<span class={["flex min-w-0 items-center whitespace-pre", item.bold && "font-bold"]}>
			{#if item.up}<Glyph name="up" width={size * 0.7} style="margin:0 {p(16)}px 0 {p(5)}px" />{/if}
			<span class="truncate">{item.up ? "../" : item.text}</span>
		</span>
		{#if item.counts}
			<span class="shrink-0"><Counts folders={item.counts.folders} files={item.counts.files} size={small} /></span>
		{:else if item.right}
			<span class={["shrink-0 whitespace-pre", item.bold && "font-bold"]} style="font-family:'Droid Sans Mono','DejaVu Sans Mono',monospace;font-size:{small}px">{item.right}</span>
		{/if}
	</div>
	<div class="absolute bg-[#888]" style="left:{p(31)}px;right:{p(31)}px;top:{p(162) + (i + 1) * height}px;height:{p(3)}px"></div>
{/each}
