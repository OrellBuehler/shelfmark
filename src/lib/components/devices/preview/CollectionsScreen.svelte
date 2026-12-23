<script lang="ts">
	import type { DeviceLook, Shelf } from "#lib/look";
	import Footer from "./Footer.svelte";
	import { collections, EXAMPLES, type Effective, type Screen } from "./model";
	import Rows from "./Rows.svelte";
	import TitleBar from "./TitleBar.svelte";

	let { screen, eff, facts, shelf }: { screen: Screen; eff: Effective; facts: DeviceLook | null; shelf: Shelf | null } = $props();

	const found = $derived(collections(!facts?.look && !shelf?.files.length ? EXAMPLES : shelf, eff));
	const perpage = $derived(facts?.look?.browser?.plainLines || 14);
</script>

<TitleBar {screen} title="Collections ({found.length})" list />
<Rows {screen} {perpage} items={found.slice(0, perpage).map((c) => ({ key: c.name, text: c.name, right: String(c.count) }))} />
<Footer {screen} pages={Math.max(1, Math.ceil(found.length / perpage))} />
