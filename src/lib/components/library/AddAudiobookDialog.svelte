<script lang="ts">
	import { untrack } from "svelte";
	import FileAudio from "@lucide/svelte/icons/file-audio";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import X from "@lucide/svelte/icons/x";
	import { api, type BookSummary } from "#lib/api";
	import { Button } from "#lib/components/ui/button";
	import * as Dialog from "#lib/components/ui/dialog";
	import { Input } from "#lib/components/ui/input";
	import { Label } from "#lib/components/ui/label";
	import { formatSize, plural } from "#lib/format";
	import { audio } from "#lib/stores/audio.svelte";
	import { imports } from "#lib/stores/imports.svelte";
	import { lib } from "#lib/stores/library.svelte";
	import Cover from "./Cover.svelte";
	import LinkEbookDialog from "./LinkEbookDialog.svelte";

	let title = $state("");
	let authors = $state("");
	let book = $state.raw<BookSummary | null>(null);
	let picking = $state(false);
	let adding = $state(false);

	const files = $derived(imports.batches[0] ?? []);
	const joined = $derived(files.length > 1 || /\.mp3$/i.test(files[0]?.name ?? ""));
	const size = $derived(files.reduce((n, f) => n + f.size, 0));
	const ready = $derived(imports.status.folder !== null);

	$effect(() => {
		void files;
		untrack(() => {
			title = "";
			authors = "";
			book = null;
		});
	});

	function choose(picked: BookSummary) {
		book = picked;
		title ||= picked.title;
		authors ||= picked.authors.join("; ");
	}

	async function createFolder() {
		adding = true;
		try {
			await api.audioAddRoot(true);
			await Promise.all([audio.refresh(), imports.load()]);
		} catch (e) {
			lib.fail("Could not add location", e);
		}
		adding = false;
	}

	function submit(e: SubmitEvent) {
		e.preventDefault();
		if (!ready) return;
		const names = authors
			.split(";")
			.map((a) => a.trim())
			.filter(Boolean);
		imports.add(files, { title: title.trim() || null, authors: names, bookId: book?.id ?? null });
		imports.skip();
	}
</script>

<Dialog.Root bind:open={() => files.length > 0, (open) => !open && imports.skip()}>
	<Dialog.Content class="flex max-h-[min(90dvh,720px)] flex-col gap-0 overflow-hidden p-0 sm:max-w-lg">
		<form class="flex min-h-0 flex-col" onsubmit={submit}>
			<header class="border-b py-3.5 pr-14 pl-6">
				<Dialog.Title>Add audiobook</Dialog.Title>
				<Dialog.Description class="mt-0.5 text-xs text-muted-foreground">
					{#if joined}
						{plural(files.length, "MP3 file")} ({formatSize(size)}) will become one M4B file with chapters.
					{:else}
						{files[0]?.name} ({formatSize(size)})
					{/if}
				</Dialog.Description>
			</header>
			<div class="thin-scroll min-h-0 flex-1 space-y-5 overflow-y-auto p-6">
				{#if joined && files.length > 1}
					<ul class="thin-scroll max-h-32 space-y-0.5 overflow-y-auto rounded-lg border bg-card px-3 py-2 text-xs">
						{#each files as f, n (f)}
							<li class="flex items-baseline gap-2">
								<span class="w-6 shrink-0 text-right text-muted-foreground tabular-nums">{n + 1}</span>
								<span class="min-w-0 flex-1 truncate" title={f.name}>{f.name}</span>
							</li>
						{/each}
					</ul>
				{/if}

				<section class="space-y-2">
					<h3 class="text-[13px] font-medium">Matching e-book</h3>
					{#if book}
						<div class="flex items-center gap-3 rounded-lg border bg-card p-2.5">
							<div class="w-9 shrink-0"><Cover {book} width={120} /></div>
							<div class="min-w-0 flex-1">
								<div class="truncate text-[13px] font-medium" title={book.title}>{book.title}</div>
								<div class="truncate text-xs text-muted-foreground">{book.authors.join(", ") || "Unknown"}</div>
							</div>
							<Button type="button" size="xs" variant="outline" onclick={() => (picking = true)}>Change</Button>
							<Button type="button" size="icon-xs" variant="ghost" aria-label="Remove the e-book" title="Remove the e-book" onclick={() => (book = null)}><X /></Button>
						</div>
					{:else}
						<Button type="button" variant="outline" size="sm" onclick={() => (picking = true)}>Choose e-book…</Button>
					{/if}
					<p class="text-xs text-muted-foreground">
						{#if book && !book.formats.includes("EPUB")}
							This book has no EPUB, so the chapters are found from the spoken headings, such as "Chapter 1".
						{:else if book}
							The EPUB's chapters are looked up in the recording.
						{:else}
							With the EPUB, chapters are found even if the narrator doesn't announce them. Without a choice, a book with the same title
							in your library is used.
						{/if}
					</p>
				</section>

				<div class="grid gap-3">
					<div class="space-y-1.5">
						<Label for="audiobook-title">Title</Label>
						<Input id="audiobook-title" bind:value={title} placeholder="Taken from the file" autocomplete="off" />
					</div>
					<div class="space-y-1.5">
						<Label for="audiobook-authors">Author</Label>
						<Input id="audiobook-authors" bind:value={authors} placeholder="Taken from the file" autocomplete="off" />
					</div>
				</div>

				{#if !ready}
					<div class="space-y-2 rounded-lg border px-3 py-2.5 text-[13px]">
						<p>Shelfmark needs a folder for audiobooks. You can also turn on "Shelfmark may add files here" for a location in Settings.</p>
						<Button type="button" size="sm" variant="outline" disabled={adding} onclick={createFolder}>
							{#if adding}<LoaderCircle class="animate-spin" />{/if}Create one in this library
						</Button>
					</div>
				{:else if imports.status.downloadSize}
					<p class="text-xs text-muted-foreground">
						The server downloads the speech recognition first ({formatSize(imports.status.downloadSize)}). The recording stays on your server.
					</p>
				{/if}
			</div>
			<footer class="flex items-center justify-end gap-2 border-t px-6 py-3">
				{#if imports.batches.length > 1}
					<span class="mr-auto text-xs text-muted-foreground">{plural(imports.batches.length - 1, "more audiobook")} after this one</span>
				{/if}
				<Button type="button" variant="ghost" onclick={() => imports.skip()}>{imports.batches.length > 1 ? "Skip" : "Cancel"}</Button>
				<Button type="submit" disabled={!ready}><FileAudio />Add audiobook</Button>
			</footer>
		</form>
	</Dialog.Content>
</Dialog.Root>

<LinkEbookDialog bind:open={picking} query={title} onpick={choose} />
