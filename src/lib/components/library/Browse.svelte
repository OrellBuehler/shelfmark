<script lang="ts">
	import { tick, untrack } from "svelte";
	import { createVirtualizer } from "@tanstack/svelte-virtual";
	import Bookmark from "@lucide/svelte/icons/bookmark";
	import ChevronLeft from "@lucide/svelte/icons/chevron-left";
	import Search from "@lucide/svelte/icons/search";
	import Trash from "@lucide/svelte/icons/trash";
	import X from "@lucide/svelte/icons/x";
	import type { CategoryItem } from "#lib/api";
	import { languageName } from "#lib/format";
	import { phone } from "#lib/phone";
	import { session } from "#lib/platform/session.svelte";
	import { lib } from "#lib/stores/library.svelte";
	import { cn } from "#lib/utils";
	import { category } from "./categories";
	import IconButton from "./IconButton.svelte";
	import Stars from "./Stars.svelte";

	const ROW = $derived(phone.current ? 44 : 32);
	const LINE =
		"flex h-8 w-full items-center gap-2.5 rounded-lg px-2.5 text-left text-[13px] outline-none focus-visible:ring-2 focus-visible:ring-ring phone:h-11 phone:text-[15px]";

	type Row = { kind: "head"; key: string; count: number } | { kind: "item"; key: string; item: CategoryItem };

	let filter = $state("");
	let root = $state<HTMLDivElement | null>(null);
	let el = $state<HTMLDivElement | null>(null);

	const all = $derived((lib.statusCategory ? [lib.statusCategory, ...lib.categories] : lib.categories).filter((c) => c.items.length));
	const open = $derived(lib.category);
	const needle = $derived(filter.trim().toLowerCase());

	const rows = $derived.by(() => {
		const out: Row[] = [];
		if (!open && !needle) return out;
		for (const cat of open ? all.filter((c) => c.key === open) : all) {
			const items = needle ? cat.items.filter((i) => i.name.toLowerCase().includes(needle)) : cat.items;
			if (!items.length) continue;
			if (!open) out.push({ kind: "head", key: cat.key, count: items.length });
			for (const item of items) out.push({ kind: "item", key: cat.key, item });
		}
		return out;
	});

	const virtualizer = createVirtualizer<HTMLDivElement, HTMLDivElement>({
		count: 0,
		getScrollElement: () => el,
		estimateSize: () => ROW,
		overscan: 12
	});

	$effect(() => {
		const count = rows.length;
		const height = ROW;
		const scroller = el;
		untrack(() => {
			if (!scroller) return;
			$virtualizer.setOptions({
				count,
				estimateSize: () => height,
				getScrollElement: () => scroller,
				getItemKey: (i) => {
					const r = rows[i];
					return r.kind === "head" ? `h:${r.key}` : `i:${r.key}:${r.item.search}`;
				}
			});
			$virtualizer.measure();
		});
	});

	async function show(key: string | null) {
		const from = lib.category;
		lib.category = key;
		filter = "";
		await tick();
		root?.querySelector<HTMLElement>(key ? "[data-back]" : `[data-category="${from}"]`)?.focus();
	}

	function leave() {
		lib.filterSheet = false;
		lib.page = "library";
	}

	function pick(item: CategoryItem, additive: boolean) {
		if (lib.page === "library" || !lib.isActive(item)) lib.toggleFilter(item, additive);
		leave();
	}

	function display(key: string, item: CategoryItem) {
		return key === "languages" ? languageName(item.name) : item.name;
	}

	function ratingValue(item: CategoryItem) {
		const m = /^(\d)/.exec(item.name);
		return m ? Number(m[1]) * 2 : null;
	}
</script>

<div bind:this={root} class="flex h-full min-h-0 flex-col">
	{#if open}
		<button type="button" data-back class={cn(LINE, "mb-1 shrink-0 gap-1.5 pl-1.5 font-semibold hover:bg-accent")} onclick={() => show(null)}>
			<ChevronLeft class="size-4 shrink-0" />
			<span class="flex-1 truncate"><span class="sr-only">Back from </span>{category(open).label}</span>
		</button>
	{/if}
	<div class="relative mb-1.5 shrink-0">
		<Search class="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
		<input
			bind:value={filter}
			placeholder={open ? "Filter" : "Filter categories"}
			aria-label={open ? `Filter ${category(open).label}` : "Filter categories"}
			class="h-8 w-full rounded-lg border border-transparent bg-foreground/5 pr-7 pl-9 text-[13px] outline-none select-text placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/40 phone:h-10 phone:text-[15px]"
			onkeydown={(e) => {
				if (e.key !== "Escape" || !(filter || open)) return;
				e.stopPropagation();
				if (filter) filter = "";
				else void show(null);
			}}
		/>
		{#if filter}
			<button
				type="button"
				aria-label="Clear filter"
				class="absolute top-1/2 right-1.5 -translate-y-1/2 rounded p-1 text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
				onclick={() => (filter = "")}
			>
				<X class="size-3.5" />
			</button>
		{/if}
	</div>

	{#if open || needle}
		<div bind:this={el} class="thin-scroll min-h-0 flex-1 overflow-y-auto">
			{#if rows.length}
				<div class="relative w-full" style="height:{$virtualizer.getTotalSize()}px">
					{#each $virtualizer.getVirtualItems() as vi (vi.key)}
						{@const row = rows[vi.index]}
						{#if row}
							<div class="absolute top-0 left-0 w-full" style="height:{ROW}px;transform:translateY({vi.start}px)">
								{#if row.kind === "head"}
									<p class="flex h-full items-end gap-2 px-2.5 pb-1.5 text-xs font-semibold text-muted-foreground">
										<span class="flex-1">{category(row.key).label}</span>
										<span class="font-normal tabular-nums">{row.count.toLocaleString()}</span>
									</p>
								{:else}
									{@const item = row.item}
									{@const active = lib.isActive(item)}
									<button
										type="button"
										title={display(row.key, item)}
										aria-pressed={active}
										class={cn(LINE, active ? "bg-soft font-medium text-soft-foreground" : "hover:bg-accent")}
										onclick={(e) => pick(item, e.ctrlKey || e.metaKey)}
									>
										{#if row.key === "rating" && ratingValue(item)}
											<Stars value={ratingValue(item)} size={12} class="flex-1" />
										{:else}
											<span class="min-w-0 flex-1 truncate">{display(row.key, item)}</span>
										{/if}
										<span class="text-xs text-muted-foreground tabular-nums">{item.count.toLocaleString()}</span>
									</button>
								{/if}
							</div>
						{/if}
					{/each}
				</div>
			{:else}
				<p class="px-3 py-6 text-center text-xs text-muted-foreground">No matching items</p>
			{/if}
		</div>
	{:else}
		<div class="thin-scroll min-h-0 flex-1 overflow-y-auto">
			{#if !lib.categories.length && !lib.loaded}
				<div class="space-y-3 p-2.5">
					{#each Array(8) as _, i (i)}
						<div class="h-4 animate-pulse rounded bg-muted" style="width:{50 + ((i * 37) % 45)}%"></div>
					{/each}
				</div>
			{:else if !all.length}
				<p class="px-3 py-6 text-center text-xs text-muted-foreground">{lib.query ? "No matching items" : "Nothing to browse yet"}</p>
			{/if}
			{#each all as cat (cat.key)}
				{@const { label, icon: Icon } = category(cat.key)}
				<button type="button" data-category={cat.key} class={cn(LINE, "hover:bg-accent")} onclick={() => show(cat.key)}>
					<Icon class="size-4 shrink-0 text-muted-foreground" />
					<span class="min-w-0 flex-1 truncate">{label}</span>
					{#if cat.items.some((i) => lib.isActive(i))}<span class="size-1.5 rounded-full bg-ribbon"></span>{/if}
					<span class="text-xs text-muted-foreground tabular-nums">{cat.items.length.toLocaleString()}</span>
				</button>
			{/each}
			{#if lib.savedSearches.length}
				<h2 class="px-2.5 pt-4 pb-1.5 text-xs font-semibold text-muted-foreground">Saved searches</h2>
				{#each lib.savedSearches as s (s.name)}
					{@const active = lib.savedQuery === s.query}
					<div class="group relative">
						<button
							type="button"
							title={s.query}
							aria-pressed={active}
							class={cn(LINE, session.isAdmin && "pr-9", active ? "bg-soft font-medium text-soft-foreground" : "hover:bg-accent")}
							onclick={() => {
								lib.setQuery(s.query);
								leave();
							}}
						>
							<Bookmark class={cn("size-4 shrink-0", !active && "text-muted-foreground")} />
							<span class="min-w-0 flex-1 truncate">{s.name}</span>
						</button>
						{#if session.isAdmin}
							<IconButton
								label="Delete saved search"
								side="right"
								icon={Trash}
								size="icon-xs"
								class="absolute top-1/2 right-1.5 -translate-y-1/2 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 active:-translate-y-1/2! pointer-coarse:opacity-100"
								onclick={() => lib.deleteSavedSearch(s.name)}
							/>
						{/if}
					</div>
				{/each}
			{/if}
		</div>
	{/if}
</div>
