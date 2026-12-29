<script lang="ts">
	import BookOpen from "@lucide/svelte/icons/book-open";
	import BookPlus from "@lucide/svelte/icons/book-plus";
	import Download from "@lucide/svelte/icons/download";
	import ExternalLink from "@lucide/svelte/icons/external-link";
	import FolderOpen from "@lucide/svelte/icons/folder-open";
	import ArrowRightLeft from "@lucide/svelte/icons/arrow-right-left";
	import Headphones from "@lucide/svelte/icons/headphones";
	import Pencil from "@lucide/svelte/icons/pencil";
	import SearchX from "@lucide/svelte/icons/search-x";
	import Send from "@lucide/svelte/icons/send";
	import Settings from "@lucide/svelte/icons/settings";
	import Sparkles from "@lucide/svelte/icons/sparkles";
	import TextSearch from "@lucide/svelte/icons/text-search";
	import Trash from "@lucide/svelte/icons/trash";
	import FileDown from "@lucide/svelte/icons/file-down";
	import FileType from "@lucide/svelte/icons/file-type";
	import { isAudioEntry } from "#lib/api";
	import { platform } from "#lib/platform";
	import { session } from "#lib/platform/session.svelte";
	import { Button } from "#lib/components/ui/button";
	import * as ContextMenu from "#lib/components/ui/context-menu";
	import { Skeleton } from "#lib/components/ui/skeleton";
	import { phone } from "#lib/phone";
	import { converter } from "#lib/stores/converter.svelte";
	import { downloads } from "#lib/stores/downloads.svelte";
	import { lib } from "#lib/stores/library.svelte";
	import BookGrid from "./BookGrid.svelte";
	import BookList from "./BookList.svelte";
	import BookTable from "./BookTable.svelte";

	const single = $derived(lib.selected.size === 1);
	const first = $derived(lib.selectedBooks[0]);
	const count = $derived(lib.selected.size);
	const ebooks = $derived(lib.selectedIds.length);
	const audioEntry = $derived(!!first && isAudioEntry(first));
	const remote = $derived(single && first?.audio?.state === "remote");
	const playable = $derived(single && !!first && first.audiobookId !== null && !remote);
	const folder = $derived(platform.caps.revealInFolder && !(remote && audioEntry));
	const downloadable = $derived(
		lib.selectedRemote.filter((t) => {
			const state = downloads.byId.get(t.id)?.state;
			return state !== "queued" && state !== "running";
		}).length
	);

	let touched: EventTarget | null = null;
	let held = false;

	function pick(el: EventTarget | null) {
		const target = (el as HTMLElement).closest<HTMLElement>("[data-book-id]");
		if (target) lib.selectContextTarget(Number(target.dataset.bookId));
		else lib.clearSelection();
	}

	function onpointerdown(e: PointerEvent) {
		touched = e.pointerType === "touch" ? e.target : null;
		held = false;
	}

	function onclickcapture(e: MouseEvent) {
		if (held) e.stopPropagation();
		held = false;
	}

	function onOpenChange(open: boolean) {
		if (!open || !touched) return;
		held = true;
		pick(touched);
	}
</script>

{#if !lib.loaded}
	<div class="grid gap-4 overflow-hidden p-5" style="grid-template-columns:repeat(auto-fill,minmax({lib.coverSize}px,1fr))">
		{#each Array(24) as _, i (i)}
			<div class="space-y-2">
				<Skeleton class="aspect-[2/3] w-full rounded-[4px]" />
				<Skeleton class="h-3 w-4/5" />
				<Skeleton class="h-3 w-1/2" />
			</div>
		{/each}
	</div>
{:else if !lib.books.length}
	<div class="flex size-full flex-col items-center justify-center gap-3 p-8 text-center">
		{#if lib.query || lib.statusFilter}
			<div class="flex size-12 items-center justify-center rounded-full bg-muted"><SearchX class="size-5 text-muted-foreground" /></div>
			<div>
				<h2 class="text-base font-semibold">No books found</h2>
				<p class="mt-1 max-w-sm text-sm text-muted-foreground">
					{#if lib.query}
						Nothing matches <code class="rounded bg-muted px-1.5 py-0.5 text-xs text-foreground select-text">{lib.query}</code>
					{:else}
						No books have this reading status.
					{/if}
				</p>
			</div>
			{#if lib.text.trim() && lib.scope !== "audiobooks"}
				<Button size="sm" onclick={() => lib.setInside(true)}><TextSearch />Search inside the books</Button>
			{/if}
			<Button variant="outline" size="sm" onclick={() => lib.clearAll()}>
				{#if !lib.filters.length}Clear search{:else if lib.appliedText.trim()}Clear search and filters{:else}Clear filters{/if}
			</Button>
		{:else if lib.scope === "audiobooks"}
			<div class="flex size-12 items-center justify-center rounded-full bg-soft"><Headphones class="size-5 text-soft-foreground" /></div>
			<div>
				<h2 class="text-base font-semibold">No audiobooks yet</h2>
				<p class="mt-1 max-w-sm text-sm text-muted-foreground">
					{session.isAdmin ? "Scan your audiobook locations or sync your Audible library to find audiobooks." : "Sync your Audible library to find audiobooks."}
				</p>
			</div>
			<Button size="sm" onclick={() => lib.openSettings(session.isAdmin ? "audiobooks" : "audible")}><Settings />Open settings</Button>
		{:else}
			<div class="flex size-12 items-center justify-center rounded-full bg-soft"><BookPlus class="size-5 text-soft-foreground" /></div>
			<div>
				<h2 class="text-base font-semibold">This library is empty</h2>
				<p class="mt-1 max-w-sm text-sm text-muted-foreground">
					{session.isAdmin ? "Add e-books from your computer, or drop files anywhere in this window." : "An admin can add e-books to it."}
				</p>
			</div>
			{#if session.isAdmin}
				<Button size="sm" onclick={() => lib.pickAndAdd()}><BookPlus />Add books</Button>
			{/if}
		{/if}
	</div>
{:else}
	<ContextMenu.Root {onOpenChange}>
		<ContextMenu.Trigger
			class="block size-full [-webkit-touch-callout:none]"
			oncontextmenu={(e) => pick(e.target)}
			{onpointerdown}
			{onclickcapture}
		>
			{#if lib.view === "grid"}
				<BookGrid />
			{:else if phone.current}
				<BookList />
			{:else}
				<BookTable />
			{/if}
		</ContextMenu.Trigger>
		<ContextMenu.Content class="w-60">
			{#if count}
				{#if count > 1}
					<ContextMenu.Label class="px-2 py-1 text-xs font-normal text-muted-foreground">{count} selected</ContextMenu.Label>
				{/if}
				{#if ebooks}
					<ContextMenu.Item disabled={!single || audioEntry} onSelect={() => lib.openSelected()}>
						<BookOpen />Read<ContextMenu.Shortcut>Enter</ContextMenu.Shortcut>
					</ContextMenu.Item>
					<ContextMenu.Item disabled={!single || audioEntry} onSelect={() => first && lib.openExternally(first)}>
						{#if platform.caps.openExternally}<ExternalLink />Open with system app{:else}<Download />Download file{/if}
					</ContextMenu.Item>
				{/if}
				{#if playable}
					<ContextMenu.Item onSelect={() => first && lib.playAudio(first)}>
						<Headphones />Play audiobook{#if audioEntry}<ContextMenu.Shortcut>Enter</ContextMenu.Shortcut>{/if}
					</ContextMenu.Item>
					<ContextMenu.Item onSelect={() => first && lib.openAudioExternally(first)}>
						{#if platform.caps.externalPlayer}<ExternalLink />Open in another player{:else}<Download />Download audiobook{/if}
					</ContextMenu.Item>
				{/if}
				{#if lib.selectedRemote.length}
					<ContextMenu.Item disabled={!downloadable} onSelect={() => lib.downloadSelected()}>
						<Download />{#if !downloadable}In the download queue{:else if downloadable > 1}Download {downloadable.toLocaleString()} from Audible{:else}Download from Audible{/if}
					</ContextMenu.Item>
				{/if}
				{#if remote}
					<ContextMenu.Item onSelect={() => first && lib.openOnAudible(first)}>
						<ExternalLink />Open on Audible{#if audioEntry}<ContextMenu.Shortcut>Enter</ContextMenu.Shortcut>{/if}
					</ContextMenu.Item>
				{/if}
				{#if ebooks && session.isAdmin}
					<ContextMenu.Separator />
					<ContextMenu.Item onSelect={() => lib.editSelected()}>
						<Pencil />{ebooks === 1 ? "Edit metadata" : `Edit ${ebooks} books`}<ContextMenu.Shortcut>E</ContextMenu.Shortcut>
					</ContextMenu.Item>
					<ContextMenu.Item onSelect={() => lib.askDownloadMetadata()}><Sparkles />Download and apply metadata</ContextMenu.Item>
					<ContextMenu.Item onSelect={() => lib.embedSelected()}><FileDown />Embed metadata into files</ContextMenu.Item>
					{#if single && first && converter.can(first)}
						<ContextMenu.Item disabled={!!converter.job} onSelect={() => lib.askConvert(first)}><FileType />Convert PDF to EPUB</ContextMenu.Item>
					{/if}
				{/if}
				{#if ebooks && platform.caps.devices}
					<ContextMenu.Separator />
					<ContextMenu.Item onSelect={() => lib.sendSelected()}><Send />Send to device</ContextMenu.Item>
				{/if}
				{#if ebooks && platform.caps.kindle}
					<ContextMenu.Separator />
					<ContextMenu.Item onSelect={() => lib.sendToKindle()}><Send />Send to Kindle</ContextMenu.Item>
				{/if}
				{#if (!ebooks || !platform.caps.devices) && (folder || (session.isAdmin && lib.selectedAudiobookIds.length))}<ContextMenu.Separator />{/if}
				{#if folder}
					<ContextMenu.Item disabled={!single} onSelect={() => first && lib.showInFolder(first)}><FolderOpen />Show in folder</ContextMenu.Item>
				{/if}
				{#if session.isAdmin && lib.selectedAudiobookIds.length}
					<ContextMenu.Item onSelect={() => lib.openTransfer()}><ArrowRightLeft />Copy or move…</ContextMenu.Item>
				{/if}
				{#if ebooks && session.isAdmin}
					<ContextMenu.Separator />
					<ContextMenu.Item variant="destructive" onSelect={() => lib.askDelete()}>
						<Trash />Delete<ContextMenu.Shortcut>Del</ContextMenu.Shortcut>
					</ContextMenu.Item>
				{/if}
			{:else}
				{#if session.isAdmin}
					<ContextMenu.Item onSelect={() => lib.pickAndAdd()}><BookPlus />Add books</ContextMenu.Item>
				{/if}
				<ContextMenu.Item onSelect={() => lib.selectAll()}>Select all<ContextMenu.Shortcut>Ctrl+A</ContextMenu.Shortcut></ContextMenu.Item>
			{/if}
		</ContextMenu.Content>
	</ContextMenu.Root>
{/if}
