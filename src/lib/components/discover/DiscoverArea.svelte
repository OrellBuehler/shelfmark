<script lang="ts">
	import { untrack } from "svelte";
	import Bookmark from "@lucide/svelte/icons/bookmark";
	import Search from "@lucide/svelte/icons/search";
	import SearchX from "@lucide/svelte/icons/search-x";
	import X from "@lucide/svelte/icons/x";
	import Sparkles from "@lucide/svelte/icons/sparkles";
	import { Button } from "#lib/components/ui/button";
	import PhoneSheet from "#lib/components/library/PhoneSheet.svelte";
	import ScopeSwitch from "#lib/components/library/ScopeSwitch.svelte";
	import * as Select from "#lib/components/ui/select";
	import { phone } from "#lib/phone";
	import { TAB_LABELS, discover } from "#lib/stores/discover.svelte";
	import { lib } from "#lib/stores/library.svelte";
	import { cn } from "#lib/utils";
	import DiscoverCard from "./DiscoverCard.svelte";
	import DiscoverDetails from "./DiscoverDetails.svelte";
	import Shelf from "./Shelf.svelte";

	const library = $derived(lib.info?.path);

	$effect(() => {
		void lib.scope;
		void lib.discoverCountry;
		void library;
		untrack(() => {
			discover.select(null);
			void discover.load();
		});
	});

	let seen = lib.info;
	$effect(() => {
		if (lib.info === seen) return;
		seen = lib.info;
		untrack(() => void discover.refreshMarks());
	});

	function onkeydown(e: KeyboardEvent) {
		if (e.key === "Escape" && discover.selected && !document.querySelector('[role="dialog"],[role="menu"]')) discover.select(null);
	}

	const grid = "grid grid-cols-[repeat(auto-fill,minmax(8.75rem,1fr))] gap-1 px-4.5 phone:px-2.5";
</script>

<svelte:window {onkeydown} />

<div class="relative flex h-full min-w-0 bg-background">
	<main class="thin-scroll min-w-0 flex-1 overflow-y-auto">
		<div class="sticky top-0 z-10 flex items-center gap-3 border-b bg-background/95 px-6 py-2.5 backdrop-blur-sm phone:static phone:flex-wrap phone:gap-2 phone:px-3 phone:py-2">
			<div class="flex items-center rounded-md bg-muted/70 p-0.5 phone:w-full" role="tablist" aria-label="Discover">
				{#each discover.tabs as tab (tab)}
					{@const on = discover.tab === tab && !discover.searched}
					<button
						type="button"
						role="tab"
						aria-selected={on}
						class={cn(
							"flex h-7 items-center justify-center gap-1.5 rounded-[5px] px-3 text-[13px] font-medium whitespace-nowrap outline-none phone:h-8 phone:flex-1 transition-colors focus-visible:ring-2 focus-visible:ring-ring",
							on ? "bg-background shadow-xs" : "text-muted-foreground hover:text-foreground"
						)}
						onclick={() => {
							discover.tabPref = tab;
							if (discover.searched) discover.clearSearch();
						}}
					>
						{TAB_LABELS[tab]}
						{#if tab === "wishlist" && discover.wanted.length}
							<span class="rounded-full bg-soft text-soft-foreground px-1.5 text-[11px] leading-4 tabular-nums">{discover.wanted.length}</span>
						{/if}
					</button>
				{/each}
			</div>
			{#if !phone.current}<ScopeSwitch />{/if}
			<form
				class="relative min-w-0 flex-1 basis-40 sm:max-w-xs"
				role="search"
				onsubmit={(e) => {
					e.preventDefault();
					void discover.search(discover.query);
				}}
			>
				<Search class="pointer-events-none absolute top-1/2 left-2 size-3.5 -translate-y-1/2 text-muted-foreground" />
				<input
					type="search"
					bind:value={discover.query}
					placeholder={phone.current ? "Title or author" : "Search for a title or author"}
					aria-label="Search the catalog"
					maxlength="200"
					class="h-7 w-full rounded-md border bg-background pr-7 pl-7 phone:h-10 text-[13px] outline-none placeholder:text-muted-foreground focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-search-cancel-button]:hidden"
					onkeydown={(e) => {
						if (e.key !== "Escape" || !(discover.query || discover.searched)) return;
						e.stopPropagation();
						discover.clearSearch();
					}}
				/>
				{#if discover.query || discover.searched}
					<button
						type="button"
						class="absolute top-1/2 right-1 flex size-5 -translate-y-1/2 phone:size-8 items-center justify-center rounded text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
						aria-label="Clear the search"
						onclick={() => discover.clearSearch()}
					>
						<X class="size-3.5" />
					</button>
				{/if}
			</form>
			{#if discover.country && (discover.searched || discover.tab !== "wishlist")}
				<div class="ml-auto flex min-w-0 items-center gap-2">
					<span class="hidden text-xs text-muted-foreground lg:inline">Charts and stores for</span>
					<Select.Root type="single" value={discover.country.code} onValueChange={(code) => (lib.discoverCountry = code)}>
						<Select.Trigger size="sm" class="h-7 text-[13px] phone:h-10! phone:max-w-36" aria-label="Country for charts and stores">
							<span class="truncate">{discover.country.name}</span>
						</Select.Trigger>
						<Select.Content align="end" class="max-h-80">
							{#each discover.countries as c (c.code)}
								<Select.Item value={c.code} label={c.name}>{c.name}</Select.Item>
							{/each}
						</Select.Content>
					</Select.Root>
				</div>
			{/if}
		</div>

		{#if discover.failed}
			<div class="m-6 flex phone:m-4 items-center gap-3 rounded-lg border border-dashed px-4 py-5 text-sm text-muted-foreground">
				<span class="min-w-0 flex-1">Discover could not be loaded. {discover.failed}</span>
				<Button variant="outline" size="sm" onclick={() => discover.load()}>Try again</Button>
			</div>
		{:else if discover.searched && discover.results}
			{@const found = discover.results}
			<section class="py-6" aria-label="Search results">
				<div class="px-6 phone:px-4">
					<h2 class="text-base leading-tight font-semibold">Results for "{discover.searched}"</h2>
					<p class="mt-0.5 text-xs text-muted-foreground">
						{lib.scope === "audiobooks"
							? "From Audible"
							: lib.scope === "ebooks"
								? "From Open Library and Project Gutenberg"
								: "From Open Library, Audible and Project Gutenberg"}
					</p>
				</div>
				{#if found.status === "loading"}
					<div class={cn(grid, "mt-2")} aria-hidden="true">
						{#each { length: 12 } as _, i (i)}
							<div class="p-1.5">
								<div class="aspect-[2/3] animate-pulse rounded-[4px] bg-muted"></div>
								<div class="mt-2 h-3 w-4/5 animate-pulse rounded bg-muted"></div>
								<div class="mt-1.5 h-2.5 w-1/2 animate-pulse rounded bg-muted"></div>
							</div>
						{/each}
					</div>
				{:else if found.status === "error"}
					<div class="mx-6 mt-3 phone:mx-4 flex items-center gap-3 rounded-lg border border-dashed px-4 py-5 text-sm text-muted-foreground">
						<span class="min-w-0 flex-1">The search could not be run. {found.message}</span>
						<Button variant="outline" size="sm" onclick={() => discover.search(discover.searched ?? "")}>Try again</Button>
					</div>
				{:else if !found.items.length}
					<div class="mx-auto flex max-w-sm flex-col items-center gap-2 px-6 py-16 text-center">
						<SearchX class="size-8 text-muted-foreground/60" />
						<p class="text-base font-semibold">Nothing found</p>
						<p class="text-sm text-muted-foreground">Try fewer words, or the author's name on its own.</p>
					</div>
				{:else}
					<div class={cn(grid, "mt-2")}>
						{#each found.items as item (item.key)}
							<DiscoverCard {item} class={cn(item.mark === "hidden" && "opacity-60")} />
						{/each}
					</div>
				{/if}
			</section>
		{:else if discover.tab === "wishlist"}
			<div class="flex flex-col gap-8 py-6 phone:gap-6 phone:py-4">
				{#if discover.wanted.length}
					<div class={grid}>
						{#each discover.wanted as item (item.key)}
							<DiscoverCard {item} />
						{/each}
					</div>
				{:else}
					<div class="mx-auto flex max-w-sm flex-col items-center gap-2 px-6 py-16 text-center">
						<Bookmark class="size-8 text-muted-foreground/60" />
						<p class="text-base font-semibold">Your wishlist is empty</p>
						<p class="text-sm text-muted-foreground">Pick a book on the other tabs and choose "Want to read" to keep it here until it is in your library.</p>
					</div>
				{/if}
				{#if discover.hidden.length}
					<section aria-label="Not interested">
						<div class="px-6 phone:px-4">
							<h2 class="text-base leading-tight font-semibold">Not interested</h2>
							<p class="mt-0.5 text-xs text-muted-foreground">These are left out of every list. Select one to bring it back.</p>
						</div>
						<div class={cn(grid, "mt-2 opacity-70")}>
							{#each discover.hidden as item (item.key)}
								<DiscoverCard {item} />
							{/each}
						</div>
					</section>
				{/if}
			</div>
		{:else}
			<div class="flex flex-col gap-8 py-6 phone:gap-6 phone:py-4">
				{#each discover.shown as shelf (shelf.id)}
					<Shelf {shelf} />
				{/each}
				{#if discover.quiet}
					<div class="mx-auto flex max-w-sm flex-col items-center gap-2 px-6 py-10 text-center">
						<Sparkles class="size-8 text-muted-foreground/60" />
						<p class="text-base font-semibold">Nothing to suggest right now</p>
						<p class="text-sm text-muted-foreground">
							Suggestions come from your series, the books you rated or finished, and the authors and tags in your library.
						</p>
					</div>
				{/if}
			</div>
		{/if}
	</main>

	{#if phone.current}
		<PhoneSheet open={!!discover.selected} title="Book details" onclose={() => discover.select(null)} class="h-[calc(100dvh-1.5rem)]!">
			{#if discover.selected}<DiscoverDetails item={discover.selected} />{/if}
		</PhoneSheet>
	{:else if discover.selected}
		<div class="w-[22rem] shrink-0 border-l max-lg:absolute max-lg:inset-y-0 max-lg:right-0 max-lg:z-20 max-lg:shadow-xl">
			<DiscoverDetails item={discover.selected} />
		</div>
	{/if}
</div>
