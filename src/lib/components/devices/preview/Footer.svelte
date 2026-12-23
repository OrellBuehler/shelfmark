<script lang="ts">
	import Glyph from "./Glyph.svelte";
	import type { Screen } from "./model";

	let { screen, pages }: { screen: Screen; pages: number } = $props();

	const p = (v: number) => Math.round((v * screen.scale) / 2.06);

	const more = $derived(pages > 1);
</script>

<div class="absolute inset-x-0 bottom-0 flex items-center justify-center" style="height:{p(93)}px;gap:{p(66)}px;font-size:{p(42)}px">
	{#each [["first", false], ["prev", false]] as const as [name, on] (name)}
		<div class="flex justify-center" style="width:{p(93)}px">
			<Glyph {name} width={p(name === "first" ? 50 : 34)} color={on ? "#000" : "#808080"} />
		</div>
	{/each}
	<span class="text-center whitespace-nowrap" style="min-width:{p(227)}px">Page 1 of {pages}</span>
	{#each [["next", more], ["last", more]] as const as [name, on] (name)}
		<div class="flex justify-center" style="width:{p(93)}px">
			<Glyph {name} width={p(name === "last" ? 50 : 34)} color={on ? "#000" : "#808080"} />
		</div>
	{/each}
</div>
