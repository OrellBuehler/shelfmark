<script lang="ts">
	import type { DeviceLook, Shelf } from "#lib/look";
	import Footer from "./Footer.svelte";
	import List from "./List.svelte";
	import { browse, EXAMPLES, mandatory, opened, type Effective, type Screen } from "./model";
	import Mosaic from "./Mosaic.svelte";
	import Rows from "./Rows.svelte";
	import TitleBar from "./TitleBar.svelte";

	let { screen, eff, facts, shelf }: { screen: Screen; eff: Effective; facts: DeviceLook | null; shelf: Shelf | null } = $props();

	const p = (v: number) => Math.round((v * screen.scale) / 2.06);
	const look = $derived(facts?.look);
	const browsed = $derived(browse(!look && !shelf?.files.length ? EXAMPLES : shelf, eff, look));
	const columns = $derived(look?.browser?.columns || 3);
	const rows = $derived(look?.browser?.rows || 3);
	const view = $derived(eff.library.view);
	const perpage = $derived.by(() => {
		if (view === "mosaic_image") return columns * rows;
		if (view === "classic") return look?.browser?.plainLines || 14;
		return look?.browser?.lines || Math.max(1, Math.floor((screen.height - p(162) - p(93) - p(2)) / screen.scale / 64));
	});
	const page = $derived(browsed.entries.slice(0, perpage));
</script>

<TitleBar {screen} title="KOReader" subtitle={browsed.subtitle} />
{#if view === "mosaic_image"}
	<Mosaic {screen} entries={page} {columns} {rows} night={eff.reading.night} progress={look?.browser?.progress ?? false} />
{:else if view === "classic"}
	<Rows
		{screen}
		{perpage}
		items={page.map((e) => ({
			key: e.key,
			up: e.kind === "up",
			text: `${e.starred ? "☆ " : ""}${e.kind === "folder" ? `${e.name}/` : e.name}`,
			bold: e.kind === "file" && !!e.item && !opened(e.item),
			counts: e.kind === "folder" ? { folders: e.folders, files: e.files } : undefined,
			right: e.kind === "file" ? mandatory(e, eff.library.sort, eff.reading.clock12) : undefined
		}))}
	/>
{:else}
	<List {screen} entries={page} {perpage} {view} night={eff.reading.night} sort={eff.library.sort} clock12={eff.reading.clock12} {look} />
{/if}
<Footer {screen} pages={Math.max(1, Math.ceil(browsed.entries.length / perpage))} />
