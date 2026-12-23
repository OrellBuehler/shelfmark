<script lang="ts">
	import { textWidth } from "./fonts";
	import Glyph from "./Glyph.svelte";
	import type { Screen } from "./model";

	let { screen, title, subtitle = "", list = false }: { screen: Screen; title: string; subtitle?: string; list?: boolean } = $props();

	const p = (v: number) => Math.round((v * screen.scale) / 2.06);

	const path = $derived.by(() => {
		const room = screen.width - p(210);
		if (textWidth(subtitle, p(38)) <= room) return subtitle;
		let rest = subtitle;
		while (rest && textWidth(`…${rest}`, p(38)) > room) rest = rest.slice(1);
		return `…${rest}`;
	});
</script>

<div class="relative overflow-hidden" style="height:{p(162)}px">
	<div class="absolute inset-x-0 text-center font-bold whitespace-nowrap" style="top:{p(13)}px;font-size:{p(50)}px;line-height:{p(69)}px">{title}</div>
	<div class="absolute inset-x-0 text-center whitespace-nowrap" style="top:{p(89)}px;font-size:{p(38)}px;line-height:{p(52)}px">{path}</div>
	<Glyph name={list ? "menu" : "home"} width={p(83)} class="absolute" style="left:{p(11)}px;top:{p(11)}px" />
	<Glyph name={list ? "close" : "plus"} width={p(83)} class="absolute" style="left:{screen.width - p(94)}px;top:{p(11)}px" />
</div>
