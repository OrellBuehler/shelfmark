<script lang="ts">
	import { onMount } from "svelte";
	import Upload from "@lucide/svelte/icons/upload";
	import * as AlertDialog from "#lib/components/ui/alert-dialog";
	import * as Resizable from "#lib/components/ui/resizable";
	import BulkEditDialog from "#lib/components/edit/BulkEditDialog.svelte";
	import EditMetadataDialog from "#lib/components/edit/EditMetadataDialog.svelte";
	import DevicesPage from "#lib/components/devices/DevicesPage.svelte";
	import ReadingPage from "#lib/components/reading/ReadingPage.svelte";
	import DevicesSheet from "#lib/components/devices/DevicesSheet.svelte";
	import DiscoverArea from "#lib/components/discover/DiscoverArea.svelte";
	import HighlightsPage from "#lib/components/highlights/HighlightsPage.svelte";
	import Activity from "#lib/components/library/Activity.svelte";
	import AddAudiobookDialog from "#lib/components/library/AddAudiobookDialog.svelte";
	import BookArea from "#lib/components/library/BookArea.svelte";
	import BookCount from "#lib/components/library/BookCount.svelte";
	import Browse from "#lib/components/library/Browse.svelte";
	import ChapterDialog from "#lib/components/library/ChapterDialog.svelte";
	import ConvertAudiobookDialog from "#lib/components/library/ConvertAudiobookDialog.svelte";
	import DetailsPanel from "#lib/components/library/DetailsPanel.svelte";
	import FilterChips from "#lib/components/library/FilterChips.svelte";
	import PhoneBar from "#lib/components/library/PhoneBar.svelte";
	import PhoneSheet from "#lib/components/library/PhoneSheet.svelte";
	import PlayerBar from "#lib/components/library/PlayerBar.svelte";
	import InsideArea from "#lib/components/library/InsideArea.svelte";
	import KindleSendDialog from "#lib/components/library/KindleSendDialog.svelte";
	import SearchIn from "#lib/components/library/SearchIn.svelte";
	import SettingsPage from "#lib/components/settings/SettingsPage.svelte";
	import SideMenu from "#lib/components/library/SideMenu.svelte";
	import TabBar from "#lib/components/library/TabBar.svelte";
	import Toolbar from "#lib/components/library/Toolbar.svelte";
	import TransferDialog from "#lib/components/library/TransferDialog.svelte";
	import Welcome from "#lib/components/library/Welcome.svelte";
	import { formatSize, isEditable, plural } from "#lib/format";
	import { phone } from "#lib/phone";
	import { platform } from "#lib/platform";
	import { session } from "#lib/platform/session.svelte";
	import { converter } from "#lib/stores/converter.svelte";
	import { imports } from "#lib/stores/imports.svelte";
	import { lib } from "#lib/stores/library.svelte";
	import { player } from "#lib/stores/player.svelte";

	const vw = typeof window === "undefined" ? 1400 : Math.max(window.innerWidth, 900);
	const pct = (px: number) => Math.round((px / vw) * 1000) / 10;

	onMount(() => {
		void lib.init();
		return platform.onFileDrop((e) => {
			if (e.type === "over") lib.dragging = session.isAdmin;
			else if (e.type === "drop") {
				lib.dragging = false;
				if (lib.info) void lib.addFiles(e.files);
			} else lib.dragging = false;
		});
	});

	$effect(() => {
		lib.savePrefs();
	});

	$effect(() => {
		document.title = lib.info ? `${lib.info.name} · Shelfmark` : "Shelfmark";
	});

	function onkeydown(e: KeyboardEvent) {
		if (!lib.info || e.defaultPrevented) return;
		const mod = e.ctrlKey || e.metaKey;
		const key = e.key.toLowerCase();
		const editable = isEditable(e.target);
		const overlay = document.querySelector('[role="dialog"],[role="alertdialog"],[role="menu"]');
		if (overlay) return;

		if (mod && key === "b") {
			e.preventDefault();
			lib.sidebarOpen = !lib.sidebarOpen;
			return;
		}

		if (lib.page !== "library") {
			const el = e.target instanceof HTMLElement ? e.target : null;
			if (e.key === " " && !mod && !editable && player.entry && !el?.closest("button, a, [role='option'], [role='slider']")) {
				e.preventDefault();
				player.toggle();
			}
			return;
		}

		if (mod && key === "f") {
			e.preventDefault();
			lib.searchEl?.focus();
			lib.searchEl?.select();
			return;
		}
		if (editable || e.altKey) return;
		const el = e.target instanceof HTMLElement ? e.target : null;
		if (el?.closest("[role='slider']")) return;
		if (e.key === "Enter" && el?.closest("button, a") && !el.closest("[role='option']")) return;
		if (e.key === " " && !mod && player.entry && !el?.closest("button, a, [role='option']")) {
			e.preventDefault();
			player.toggle();
			return;
		}

		if (key === "/" && !mod) {
			e.preventDefault();
			lib.searchEl?.focus();
		} else if (lib.inside) {
			return;
		} else if (mod && key === "a") {
			e.preventDefault();
			lib.selectAll();
		} else if (mod) {
			return;
		} else if (e.key === "Escape") {
			lib.clearSelection();
		} else if (e.key === "ArrowDown") {
			e.preventDefault();
			lib.move(0, 1, e.shiftKey);
		} else if (e.key === "ArrowUp") {
			e.preventDefault();
			lib.move(0, -1, e.shiftKey);
		} else if (e.key === "ArrowRight" && lib.view === "grid") {
			e.preventDefault();
			lib.move(1, 0, e.shiftKey);
		} else if (e.key === "ArrowLeft" && lib.view === "grid") {
			e.preventDefault();
			lib.move(-1, 0, e.shiftKey);
		} else if (e.key === "Home" || e.key === "End") {
			e.preventDefault();
			const i = e.key === "Home" ? 0 : lib.books.length - 1;
			lib.selectIndex(i, { shift: e.shiftKey });
			lib.scrollTo?.(i);
		} else if (e.key === "Enter") {
			e.preventDefault();
			lib.openSelected();
		} else if (key === "e") {
			e.preventDefault();
			lib.editSelected();
		} else if (key === "i") {
			lib.detailsOpen = !lib.detailsOpen;
		} else if (e.key === "Delete") {
			e.preventDefault();
			lib.askDelete();
		}
	}

	const detailsShown = $derived(lib.detailsSheet && lib.selected.size > 0);
	const sidebarMin = pct(200);
	const sidebarMax = pct(460);
	const detailsMin = pct(360);
	const detailsMax = pct(700);
	const PAGES = { discover: DiscoverArea, highlights: HighlightsPage, reading: ReadingPage, devices: DevicesPage, settings: SettingsPage };
	const Page = $derived(lib.page === "library" ? null : PAGES[lib.page]);
	const SHEET = "overflow-hidden rounded-2xl border bg-background";
	const GAP = "w-2.5 bg-transparent after:inset-y-[45%] after:rounded-full after:transition-colors hover:after:bg-foreground/25 data-[active]:after:bg-primary";
</script>

<svelte:window {onkeydown} onbeforeunload={(e) => imports.uploading && e.preventDefault()} />

{#snippet books()}
	{#if lib.inside}
		<div class="min-h-0 flex-1"><InsideArea /></div>
	{:else}
		<FilterChips />
		<div class="min-h-0 flex-1"><BookArea /></div>
	{/if}
{/snippet}

{#if !lib.ready}
	<div class="size-full bg-background"></div>
{:else if !lib.info}
	<Welcome />
{:else}
	{#if phone.current}
		<div class="flex h-dvh flex-col">
			<PhoneBar />
			{#if Page}
				<div class="min-h-0 flex-1"><Page /></div>
			{:else}
				<main class="flex min-h-0 flex-1 flex-col">
					<SearchIn />
					{@render books()}
				</main>
				<PhoneSheet open={lib.filterSheet} title="Filter" onclose={() => (lib.filterSheet = false)} class="h-[85dvh]!">
					<div class="min-h-0 flex-1 bg-sidebar p-2 pb-0"><Browse /></div>
					<p class="border-t bg-sidebar px-4 py-2.5 text-center text-xs text-muted-foreground"><BookCount /></p>
				</PhoneSheet>
				<PhoneSheet
					open={detailsShown}
					title={lib.selected.size > 1 ? "Selected books" : "Book details"}
					onclose={() => lib.closeDetails()}
					class="h-[calc(100dvh-1.5rem)]!"
				>
					<DetailsPanel />
				</PhoneSheet>
			{/if}
			<PlayerBar />
			<Activity />
			<TabBar />
		</div>
	{:else}
		<div class="h-dvh bg-sidebar p-2.5">
			<Resizable.PaneGroup direction="horizontal">
				{#if lib.sidebarOpen}
					<Resizable.Pane
						order={1}
						defaultSize={lib.sidebarSize}
						minSize={sidebarMin}
						maxSize={sidebarMax}
						onResize={(s) => (lib.sidebarSize = Math.round(s * 10) / 10)}
					>
						<SideMenu />
					</Resizable.Pane>
					<Resizable.Handle class={GAP} aria-label="Resize the menu" />
				{:else}
					<div class="mr-2.5 w-10 shrink-0"><SideMenu /></div>
				{/if}
				<Resizable.Pane order={2} minSize={30} class="flex flex-col gap-2.5">
					{#if Page}
						<div class="{SHEET} min-h-0 flex-1"><Page /></div>
					{:else}
						<Resizable.PaneGroup direction="horizontal" class="min-h-0 flex-1">
							<Resizable.Pane order={1} minSize={30} class={SHEET}>
								<main class="flex h-full min-w-0 flex-col">
									<Toolbar />
									<SearchIn />
									{@render books()}
								</main>
							</Resizable.Pane>
							{#if lib.detailsOpen}
								<Resizable.Handle class={GAP} aria-label="Resize the details" />
								<Resizable.Pane
									order={2}
									defaultSize={lib.detailsSize}
									minSize={detailsMin}
									maxSize={detailsMax}
									onResize={(s) => (lib.detailsSize = Math.round(s * 10) / 10)}
									class={SHEET}
								>
									<DetailsPanel />
								</Resizable.Pane>
							{/if}
						</Resizable.PaneGroup>
					{/if}
					<PlayerBar />
				</Resizable.Pane>
			</Resizable.PaneGroup>
		</div>
	{/if}

	{#if lib.dragging}
		<div class="pointer-events-none fixed inset-0 z-50 flex items-center justify-center bg-background/70 backdrop-blur-sm">
			<div class="m-6 flex size-full max-h-[calc(100%-3rem)] flex-col items-center justify-center gap-3 rounded-2xl border-2 border-dashed border-primary">
				<Upload class="size-8 text-primary" />
				<p class="text-lg font-semibold">Drop {imports.status.available ? "e-books or audiobooks" : "e-books"} to add them</p>
			</div>
		</div>
	{/if}

	{#if session.isAdmin}
		<EditMetadataDialog bind:open={lib.editOpen} bookId={lib.editId} onsaved={() => lib.reload()} />
		<BulkEditDialog bind:open={lib.bulkOpen} bookIds={lib.bulkIds} onsaved={() => lib.reload()} />
	{/if}
	{#if platform.caps.devices}
		<DevicesSheet bind:open={lib.devicesOpen} selectedIds={lib.selectedIds} onchanged={() => lib.reload()} />
	{/if}
	{#if platform.caps.kindle}
		<KindleSendDialog bind:open={lib.kindleOpen} />
	{/if}
	{#if session.isAdmin}
		<TransferDialog bind:open={lib.transferOpen} ids={lib.transferIds} />
	{/if}
	{#if session.isAdmin && platform.kind === "web"}
		<AddAudiobookDialog />
		<ConvertAudiobookDialog />
		<ChapterDialog />
	{/if}

	<AlertDialog.Root bind:open={lib.metaOpen}>
		<AlertDialog.Content>
			<AlertDialog.Header>
				<AlertDialog.Title>Download metadata for {plural(lib.selectedIds.length, "book")}?</AlertDialog.Title>
				<AlertDialog.Description>
					Title, authors, description, tags, publisher, date, languages and cover are replaced with what Open Library
					and Google Books return. Books without a confident match are left unchanged. Your ratings are kept.
				</AlertDialog.Description>
			</AlertDialog.Header>
			<AlertDialog.Footer>
				<AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
				<AlertDialog.Action onclick={() => {
						lib.metaOpen = false;
						void lib.downloadMetadataSelected();
					}}>Download and apply</AlertDialog.Action>
			</AlertDialog.Footer>
		</AlertDialog.Content>
	</AlertDialog.Root>

	<AlertDialog.Root bind:open={lib.convertOpen}>
		<AlertDialog.Content>
			<AlertDialog.Header>
				<AlertDialog.Title>Convert the PDF to EPUB?</AlertDialog.Title>
				<AlertDialog.Description>
					The pages of "{lib.convertBook?.title}" are read with text recognition and added to the book as an EPUB. The PDF
					stays.
					{#if converter.status.downloadSize}
						The text recognition is downloaded first ({formatSize(converter.status.downloadSize)}).
					{/if}
					{#if lib.convertBook?.formats.includes("EPUB")}
						<strong class="font-medium text-foreground">The EPUB this book already has will be replaced.</strong>
					{/if}
				</AlertDialog.Description>
			</AlertDialog.Header>
			<AlertDialog.Footer>
				<AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
				<AlertDialog.Action onclick={() => {
						lib.convertOpen = false;
						void lib.convertToEpub();
					}}>{lib.convertBook?.formats.includes("EPUB") ? "Replace the EPUB" : "Convert"}</AlertDialog.Action>
			</AlertDialog.Footer>
		</AlertDialog.Content>
	</AlertDialog.Root>

	<AlertDialog.Root bind:open={lib.deleteOpen}>
		<AlertDialog.Content>
			<AlertDialog.Header>
				<AlertDialog.Title>Delete {plural(lib.selectedIds.length, "book")}?</AlertDialog.Title>
				<AlertDialog.Description>
					{#if lib.selectedEbooks.length === 1}
						"{lib.selectedEbooks[0].title}" and its files will be moved to the library's trash.
					{:else}
						The selected books and all their files will be moved to the library's trash.
					{/if}
					{#if lib.selectedEbooks.some((b) => b.audio)}
						Linked audiobooks are not deleted.
					{/if}
					{#if lib.selectedEbooks.length < lib.selected.size}
						Selected audiobooks without an ebook are left alone.
					{/if}
				</AlertDialog.Description>
			</AlertDialog.Header>
			<AlertDialog.Footer>
				<AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
				<AlertDialog.Action variant="destructive" onclick={() => {
						lib.deleteOpen = false;
						void lib.deleteSelected();
					}}>Delete</AlertDialog.Action>
			</AlertDialog.Footer>
		</AlertDialog.Content>
	</AlertDialog.Root>
{/if}
