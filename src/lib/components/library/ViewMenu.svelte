<script lang="ts">
	import ChevronDown from "@lucide/svelte/icons/chevron-down";
	import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
	import type { SortField } from "#lib/api";
	import { Button } from "#lib/components/ui/button";
	import * as DropdownMenu from "#lib/components/ui/dropdown-menu";
	import { phone } from "#lib/phone";
	import { lib, type ViewMode } from "#lib/stores/library.svelte";

	const MIN = 110;
	const MAX = 280;

	const all: { value: SortField; label: string }[] = [
		{ value: "title", label: "Title" },
		{ value: "author", label: "Author" },
		{ value: "series", label: "Series" },
		{ value: "added", label: "Date added" },
		{ value: "published", label: "Date published" },
		{ value: "modified", label: "Date modified" },
		{ value: "rating", label: "Rating" },
		{ value: "size", label: "Size" },
		{ value: "publisher", label: "Publisher" },
		{ value: "duration", label: "Length" }
	];
	const fields = $derived(lib.audiobooksExist && lib.scope !== "ebooks" ? all : all.filter((f) => f.value !== "duration"));
	const current = $derived(fields.find((f) => f.value === lib.sortBy)?.label ?? "Sort");

	function resize(e: KeyboardEvent) {
		const step = { ArrowLeft: -10, ArrowRight: 10 }[e.key];
		if (!step) return;
		e.preventDefault();
		e.stopPropagation();
		lib.coverSize = Math.min(MAX, Math.max(MIN, lib.coverSize + step));
	}
</script>

<DropdownMenu.Root>
	<DropdownMenu.Trigger>
		{#snippet child({ props })}
			{#if phone.current}
				<Button {...props} variant="ghost" size="icon-lg" aria-label="Sort and view"><SlidersHorizontal class="size-5" /></Button>
			{:else}
				<Button {...props} variant="secondary" size="sm" class="px-3" aria-label="Sort and view: {current}">
					<SlidersHorizontal class="hidden @max-lg:block" />
					<span class="@max-lg:hidden">{current}</span>
					<ChevronDown class="text-muted-foreground" />
				</Button>
			{/if}
		{/snippet}
	</DropdownMenu.Trigger>
	<DropdownMenu.Content align="end" class="w-52">
		<DropdownMenu.Label class="px-2 py-1 text-xs font-normal text-muted-foreground">View</DropdownMenu.Label>
		<DropdownMenu.RadioGroup value={lib.view} onValueChange={(v) => (lib.view = v as ViewMode)}>
			<DropdownMenu.RadioItem value="grid" closeOnSelect={phone.current}>Covers</DropdownMenu.RadioItem>
			<DropdownMenu.RadioItem value="table" closeOnSelect={phone.current}>{phone.current ? "List" : "Table"}</DropdownMenu.RadioItem>
		</DropdownMenu.RadioGroup>
		{#if lib.view === "grid" && !phone.current}
			<DropdownMenu.Item closeOnSelect={false} class="gap-3" onkeydown={resize}>
				<span class="shrink-0">Cover size</span>
				<input type="range" tabindex="-1" class="h-1.5 w-full min-w-0 cursor-pointer accent-primary" bind:value={lib.coverSize} min={MIN} max={MAX} step="2" aria-label="Cover size" />
			</DropdownMenu.Item>
		{/if}
		<DropdownMenu.Separator />
		<DropdownMenu.Label class="px-2 py-1 text-xs font-normal text-muted-foreground">Sort by</DropdownMenu.Label>
		<DropdownMenu.RadioGroup value={lib.sortBy} onValueChange={(v) => lib.setSort(v as SortField, lib.descending)}>
			{#each fields as f (f.value)}
				<DropdownMenu.RadioItem value={f.value} closeOnSelect={phone.current}>{f.label}</DropdownMenu.RadioItem>
			{/each}
		</DropdownMenu.RadioGroup>
		<DropdownMenu.Separator />
		<DropdownMenu.RadioGroup value={lib.descending ? "desc" : "asc"} onValueChange={(v) => lib.setDescending(v === "desc")}>
			<DropdownMenu.RadioItem value="asc" closeOnSelect={phone.current}>Ascending</DropdownMenu.RadioItem>
			<DropdownMenu.RadioItem value="desc" closeOnSelect={phone.current}>Descending</DropdownMenu.RadioItem>
		</DropdownMenu.RadioGroup>
	</DropdownMenu.Content>
</DropdownMenu.Root>
