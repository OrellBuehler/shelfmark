<script lang="ts">
	import ListFilter from "@lucide/svelte/icons/list-filter";
	import Plus from "@lucide/svelte/icons/plus";
	import { Button } from "#lib/components/ui/button";
	import { session } from "#lib/platform/session.svelte";
	import { lib } from "#lib/stores/library.svelte";
	import ScopeSwitch from "./ScopeSwitch.svelte";
	import SearchBar from "./SearchBar.svelte";
	import SortMenu from "./SortMenu.svelte";
</script>

{#if lib.page === "library"}
	<header class="flex shrink-0 flex-col gap-2 border-b bg-background px-3 py-2">
		<div class="flex items-center gap-1">
			<SearchBar />
			<Button variant="ghost" size="icon-lg" class="relative" aria-label="Filter books" aria-haspopup="dialog" onclick={() => (lib.filterSheet = true)}>
				<ListFilter class="size-5" />
				{#if lib.filters.length}<span class="absolute top-1.5 right-1.5 size-2 rounded-full bg-ribbon"></span>{/if}
			</Button>
			<SortMenu />
			{#if session.isAdmin}
				<Button variant="ghost" size="icon-lg" aria-label="Add books" onclick={() => lib.pickAndAdd()}><Plus class="size-5" /></Button>
			{/if}
		</div>
		<ScopeSwitch />
	</header>
{:else if lib.page === "discover" && lib.audioSource}
	<header class="shrink-0 border-b bg-background px-3 py-2"><ScopeSwitch /></header>
{/if}
