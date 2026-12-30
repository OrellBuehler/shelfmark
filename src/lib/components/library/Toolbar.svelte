<script lang="ts">
	import PanelRight from "@lucide/svelte/icons/panel-right";
	import Plus from "@lucide/svelte/icons/plus";
	import { Button } from "#lib/components/ui/button";
	import { formatSize, plural } from "#lib/format";
	import { session } from "#lib/platform/session.svelte";
	import { inside } from "#lib/stores/inside.svelte";
	import { lib } from "#lib/stores/library.svelte";
	import BookCount from "./BookCount.svelte";
	import IconButton from "./IconButton.svelte";
	import ScopeSwitch from "./ScopeSwitch.svelte";
	import SearchBar from "./SearchBar.svelte";
	import ViewMenu from "./ViewMenu.svelte";
</script>

<header class="@container shrink-0 px-5 pt-4 pb-2">
	<div class="flex items-center gap-2">
		<SearchBar />
		{#if session.isAdmin}
			<Button size="lg" class="rounded-lg px-3.5" onclick={() => lib.pickAndAdd()}>
				<Plus />
				<span class="@max-lg:sr-only">Add books</span>
			</Button>
		{/if}
	</div>
	<div class="mt-3 flex items-center gap-2">
		<h1 class="text-xl font-bold tracking-tight">Library</h1>
		<p class="min-w-0 flex-1 truncate pt-0.5 text-[13px] text-muted-foreground" aria-live="polite">
			{#if lib.selected.size > 1}
				<span class="tabular-nums">{lib.selected.size.toLocaleString()} selected{#if lib.selectedSize}{" · "}{formatSize(lib.selectedSize)}{/if}</span>
			{:else if lib.inside}
				{#if inside.found}<span class="tabular-nums">{inside.count.toLocaleString()}{inside.found.more ? "+" : ""} {inside.count === 1 ? "passage" : "passages"} in {plural(inside.found.books.length, "book")}</span>{/if}
			{:else}
				<BookCount />
			{/if}
		</p>
		<ScopeSwitch />
		{#if !lib.inside}<ViewMenu />{/if}
		<IconButton
			label={lib.detailsOpen ? "Hide details" : "Show details"}
			shortcut="I"
			icon={PanelRight}
			onclick={() => (lib.detailsOpen = !lib.detailsOpen)}
			aria-pressed={lib.detailsOpen}
		/>
	</div>
</header>
