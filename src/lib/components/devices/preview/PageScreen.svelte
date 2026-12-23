<script lang="ts">
	import type { DeviceLook } from "#lib/look";
	import Glyph from "./Glyph.svelte";
	import { clock, drawnFont, type Effective, type Screen } from "./model";
	import { HEADING, PARAGRAPHS } from "./sample";

	let { screen, eff, facts }: { screen: Screen; eff: Effective; facts: DeviceLook | null } = $props();

	const p = (v: number) => Math.round((v * screen.scale) / 2.06);
	const units = (n: number) => Math.ceil(n * screen.scale);
	const time = new Date();

	const size = $derived(units(eff.reading.size));
	const natural = $derived(Math.round(size * 1.362));
	const pitch = $derived(Math.floor((natural * eff.reading.spacing) / 100));
	const sides = $derived(units(eff.reading.sides));
	const top = $derived(units(eff.reading.ends));
	const bottom = $derived(screen.height - p(32) - units(eff.reading.ends));
	const family = $derived(drawnFont(eff.reading.font));
	let head = $state(0);
	const lines = $derived(Math.max(0, Math.floor((bottom - top - head) / pitch)));
	const book = $derived(facts?.look?.book);
	const count = $derived(book?.page && book.pages ? { page: book.page, pages: book.pages } : { page: 1, pages: 9 });
</script>

<div class="absolute" lang="en" style="left:{sides}px;right:{sides}px;top:{top}px;font-family:'{family}';font-size:{size}px;hyphens:manual;word-spacing:-0.055em">
	<div class="flow-root" bind:offsetHeight={head}>
		<div class="font-bold" style="font-size:{size * 1.5}px;line-height:{Math.round(pitch * 1.5)}px;margin:{Math.round(size * 1.05)}px 0 {Math.round(size * 0.73)}px">{HEADING}</div>
	</div>
	<div class="overflow-hidden" style="height:{lines * pitch + Math.max(0, Math.round((natural - pitch) / 2 - size * 0.13))}px;line-height:{pitch}px">
		{#each PARAGRAPHS as paragraph, i (i)}
			<p class="text-justify" style="text-indent:{Math.round(size * 1.2)}px">{paragraph}</p>
		{/each}
	</div>
</div>

<div class="absolute flex items-center" style="left:{p(21)}px;right:{p(22)}px;top:{screen.height - p(32)}px;height:{p(29)}px;gap:{p(20)}px;font-size:{p(29)}px">
	<div class="relative flex-1 border-black" style="height:{p(15)}px;border-width:{p(3)}px;border-radius:{p(5)}px">
		<div class="absolute bg-[#888]" style="left:{p(7)}px;top:{p(3)}px;height:{p(3)}px;width:calc((100% - {p(14)}px) * {count.page / count.pages})"></div>
		{#each [1, 4, 7] as tick (tick)}
			<div class="absolute bg-black" style="left:calc({p(7)}px + (100% - {p(14)}px) * {tick / 9});top:{p(3)}px;width:{p(5)}px;height:{p(3)}px"></div>
		{/each}
	</div>
	<span class="flex items-center whitespace-pre">
		{count.page} / {count.pages} | <Glyph name="clock" width={p(18)} style="margin-right:{p(8)}px" />{clock(time, eff.reading.clock12)}
	</span>
</div>
