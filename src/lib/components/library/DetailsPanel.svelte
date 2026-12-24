<script lang="ts">
	import { goto } from "$app/navigation";
	import ArrowRightLeft from "@lucide/svelte/icons/arrow-right-left";
	import BookOpen from "@lucide/svelte/icons/book-open";
	import Download from "@lucide/svelte/icons/download";
	import ExternalLink from "@lucide/svelte/icons/external-link";
	import FileType from "@lucide/svelte/icons/file-type";
	import FolderOpen from "@lucide/svelte/icons/folder-open";
	import Info from "@lucide/svelte/icons/info";
	import ListChecks from "@lucide/svelte/icons/list-checks";
	import Pencil from "@lucide/svelte/icons/pencil";
	import Send from "@lucide/svelte/icons/send";
	import Trash from "@lucide/svelte/icons/trash";
	import { api, bookFileUrl, isAudioEntry, type Book } from "#lib/api";
	import { Button } from "#lib/components/ui/button";
	import { identifierLinks, formatDate, formatDateTime, formatSize, languageName, plural } from "#lib/format";
	import { openLink, saveFile } from "#lib/links";
	import { platform } from "#lib/platform";
	import { session } from "#lib/platform/session.svelte";
	import { sanitizeHtml } from "#lib/sanitize";
	import { converter } from "#lib/stores/converter.svelte";
	import { lib } from "#lib/stores/library.svelte";
	import AudiobookDetails from "./AudiobookDetails.svelte";
	import AudiobookSection from "./AudiobookSection.svelte";
	import Cover from "./Cover.svelte";
	import DetailsCover from "./DetailsCover.svelte";
	import MyRating from "./MyRating.svelte";
	import Stars from "./Stars.svelte";
	import StatusToggle from "./StatusToggle.svelte";

	const summary = $derived(lib.selectedBooks.length === 1 ? lib.selectedBooks[0] : null);
	const key = $derived(summary ? `${summary.id}:${summary.lastModified}` : null);

	let detail = $state<Book | null>(null);
	let token = 0;

	$effect(() => {
		const k = key;
		const id = summary?.id;
		if (k === null || id === undefined || (summary && isAudioEntry(summary))) {
			detail = null;
			return;
		}
		const mine = ++token;
		const timer = setTimeout(() => {
			api.getBook(id).then(
				(b) => {
					if (mine === token) detail = b;
				},
				(e) => lib.fail("Could not load book details", e)
			);
		}, 60);
		return () => clearTimeout(timer);
	});

	const progress = $derived(summary ? (lib.progress[summary.id] ?? 0) : 0);
	const book = $derived(summary && detail && detail.id === summary.id ? detail : null);
	let review = $state.raw<{ key: string; spots: number } | null>(null);

	$effect(() => {
		const k = key;
		if (!k || !book || !session.isAdmin || !["PDF", "EPUB"].every((f) => book.formats.includes(f))) return;
		api.reviewSpots(book.id).then(
			(spots) => {
				if (k === key) review = spots === null ? null : { key: k, spots };
			},
			() => {}
		);
	});

	const html = $derived(book?.comments ? sanitizeHtml(book.comments) : "");
	const ids = $derived(book ? identifierLinks(book.identifiers) : []);
	const fileMap = $derived(new Map((book?.files ?? []).map((f) => [f.format.toUpperCase(), f])));
	const stack = $derived(lib.selectedBooks.slice(0, 4));
	const noun = $derived(lib.selectedEbooks.length === lib.selected.size ? "book" : lib.selectedEbooks.length ? "item" : "audiobook");

	function onLinkClick(e: MouseEvent) {
		const a = (e.target as HTMLElement).closest("a");
		if (!a) return;
		e.preventDefault();
		openLink(a.href);
	}
</script>

<aside class="thin-scroll flex h-full flex-col overflow-y-auto bg-background text-sm" aria-label="Book details">
	{#if summary && isAudioEntry(summary)}
		{#key summary.id}
			<AudiobookDetails entry={summary} />
		{/key}
	{:else if summary}
		<DetailsCover book={summary} />
		<div class="flex flex-col gap-5 p-5 select-text">
			<div>
				<h2 class="text-[22px] leading-tight font-bold tracking-tight text-balance">{summary.title}</h2>
				<p class="mt-1 text-[13px] text-muted-foreground">
					{#each summary.authors as a, i (a)}
						{#if i > 0}<span class="mr-1">,</span>{/if}<button
							type="button"
							class="rounded-sm underline-offset-2 outline-none hover:text-foreground hover:underline focus-visible:ring-2 focus-visible:ring-ring"
							onclick={() => lib.addFilter(`authors:"=${a}"`)}>{a}</button
						>
					{:else}
						Unknown author
					{/each}
				</p>
				{#if summary.series}
					<button
						type="button"
						class="mt-1 rounded-sm text-[13px] text-muted-foreground underline-offset-2 outline-none hover:text-foreground hover:underline focus-visible:ring-2 focus-visible:ring-ring"
						onclick={() => lib.addFilter(`series:"=${summary.series}"`)}
					>
						{summary.series} <span class="tabular-nums">#{summary.seriesIndex}</span>
					</button>
				{/if}
				<div class="mt-2.5 grid grid-cols-[4.5rem_1fr] items-center gap-y-0.5 text-[13px]">
					<span class="text-muted-foreground">Rating</span>
					<Stars value={summary.rating} size={16} onchange={session.isAdmin ? (r) => lib.setRating(summary.id, r) : undefined} class="-ml-0.5" />
					<MyRating book={summary} />
				</div>
			</div>

			{#if progress > 0}
				<div class="flex items-center gap-3 text-[13px] font-medium tabular-nums">
					<div class="h-1.5 flex-1 overflow-hidden rounded-full bg-foreground/15">
						<div class="h-full rounded-full bg-ribbon" style="width:{Math.round(progress * 100)}%"></div>
					</div>
					{Math.round(progress * 100)}% read
				</div>
			{/if}

			<div class="flex gap-2">
				<Button class="h-11 flex-1 rounded-xl text-[15px]" onclick={() => lib.readBook(summary)}>
					<BookOpen />{progress > 0 && progress < 0.99 ? "Continue" : "Read"}
				</Button>
				{#if session.isAdmin}
					<Button variant="secondary" class="size-11 rounded-xl" aria-label="Edit" title="Edit metadata" onclick={() => lib.editSelected()}><Pencil /></Button>
				{/if}
				{#if platform.caps.devices}
					<Button variant="secondary" class="size-11 rounded-xl" aria-label="Send to device" title="Send to device" onclick={() => lib.sendSelected()}>
						<Send />
					</Button>
				{/if}
				{#if platform.caps.kindle}
					<Button variant="secondary" class="size-11 rounded-xl" aria-label="Send to Kindle" title="Send to Kindle" onclick={() => lib.sendToKindle()}>
						<Send />
					</Button>
				{/if}
			</div>

			<StatusToggle book={summary} />

			{#if summary.tags.length}
				<div class="flex flex-wrap gap-1.5">
					{#each summary.tags as t (t)}
						<button
							type="button"
							class="rounded-full bg-secondary px-2.5 py-0.5 text-xs font-medium text-secondary-foreground outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
							onclick={() => lib.addFilter(`tags:"=${t}"`)}>{t}</button
						>
					{/each}
				</div>
			{/if}

			{#if book}
				{#if html}
					<div class="comments text-[13px] leading-relaxed text-foreground/90" onclick={onLinkClick} role="presentation">
						{@html html}
					</div>
				{/if}
			{:else}
				<div class="space-y-2">
					<div class="h-3 w-full animate-pulse rounded bg-muted"></div>
					<div class="h-3 w-11/12 animate-pulse rounded bg-muted"></div>
					<div class="h-3 w-2/3 animate-pulse rounded bg-muted"></div>
				</div>
			{/if}

			<dl class="grid grid-cols-[88px_1fr] gap-x-3 gap-y-2 text-[13px]">
				{#if summary.publisher}
					<dt class="text-muted-foreground">Publisher</dt>
					<dd class="min-w-0">
						<button
							type="button"
							class="max-w-full truncate rounded-sm text-left underline-offset-2 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
							onclick={() => lib.addFilter(`publisher:"=${summary.publisher}"`)}>{summary.publisher}</button
						>
					</dd>
				{/if}
				{#if formatDate(summary.pubdate)}
					<dt class="text-muted-foreground">Published</dt>
					<dd>{formatDate(summary.pubdate)}</dd>
				{/if}
				{#if summary.languages.length}
					<dt class="text-muted-foreground">Language</dt>
					<dd>{summary.languages.map(languageName).join(", ")}</dd>
				{/if}
				<dt class="text-muted-foreground">Added</dt>
				<dd>{formatDateTime(summary.timestamp)}</dd>
				<dt class="text-muted-foreground">Modified</dt>
				<dd>{formatDateTime(summary.lastModified)}</dd>
				<dt class="text-muted-foreground">Size</dt>
				<dd class="tabular-nums">{formatSize(summary.size)}</dd>
			</dl>

			{#if ids.length}
				<section>
					<h3 class="mb-2 text-sm font-semibold">Identifiers</h3>
					<ul class="space-y-2 text-[13px]">
						{#each ids as id (id.label + id.value)}
							<li>
								<div class="flex items-baseline gap-2">
									<span class="w-24 shrink-0 text-muted-foreground">{id.label}</span>
									<span class="min-w-0 flex-1 truncate font-mono text-xs" title={id.value}>{id.value}</span>
								</div>
								{#if id.urls.length}
									<div class="mt-0.5 flex flex-wrap gap-x-3 pl-26">
										{#each id.urls as u (u.url)}
											<button
												type="button"
												class="inline-flex items-center gap-1 rounded-sm text-xs text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
												onclick={() => openLink(u.url)}
											>
												{u.name}<ExternalLink class="size-3" />
											</button>
										{/each}
									</div>
								{/if}
							</li>
						{/each}
					</ul>
				</section>
			{/if}

			<section>
				<h3 class="mb-2 text-sm font-semibold">Formats</h3>
				<ul class="space-y-1">
					{#each summary.formats as f (f)}
						<li class="flex items-center gap-2 rounded-md border bg-card px-2.5 py-1.5">
							<span class="rounded bg-secondary px-1.5 py-0.5 text-[10px] font-semibold uppercase">{f}</span>
							<span class="flex-1 text-xs text-muted-foreground tabular-nums">
								{fileMap.get(f.toUpperCase()) ? formatSize(fileMap.get(f.toUpperCase())!.size) : ""}
							</span>
							<Button variant="ghost" size="xs" onclick={() => lib.readBook(summary, f)}>Read</Button>
							{#if !platform.caps.openExternally}
								<Button variant="ghost" size="icon-xs" aria-label="Download {f}" title="Download {f}" onclick={() => saveFile(bookFileUrl(summary.id, f, true))}>
									<Download />
								</Button>
							{/if}
						</li>
					{/each}
				</ul>
				{#if converter.can(summary)}
					<Button variant="outline" size="sm" class="mt-2 w-full" disabled={!!converter.job} onclick={() => lib.askConvert(summary)}>
						<FileType />{converter.job?.id === summary.id ? "Converting to EPUB" : "Convert to EPUB"}
					</Button>
				{/if}
				{#if review?.key === key}
					<Button variant="outline" size="sm" class="mt-2 w-full" onclick={() => goto(`/review/${summary.id}`)}>
						<ListChecks />Check the EPUB{review?.spots ? ` (${plural(review.spots, "open spot")})` : ""}
					</Button>
				{/if}
			</section>

			{#if summary.audio}
				<AudiobookSection {summary} />
			{/if}

			{#if book}
				<div class="flex items-start gap-2 text-xs text-muted-foreground">
					{#if platform.caps.revealInFolder}
						<button
							type="button"
							class="mt-px shrink-0 rounded-sm outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
							aria-label="Show in folder"
							title="Show in folder"
							onclick={() => lib.showInFolder(summary)}
						>
							<FolderOpen class="size-3.5" />
						</button>
					{/if}
					<span class="min-w-0 font-mono break-all">{book.path}</span>
				</div>
			{/if}
		</div>
	{:else if lib.selected.size > 1}
		<div class="flex flex-col gap-5 p-4">
			<div class="relative mx-auto mt-4 mb-2 h-56 w-full max-w-[220px]">
				{#each stack as b, i (b.id)}
					{@const n = stack.length}
					<div
						class="absolute top-0 left-1/2 w-32 -translate-x-1/2 shadow-lg shadow-black/25"
						style="transform:translateX(calc(-50% + {(i - (n - 1) / 2) * 34}px)) rotate({(i - (n - 1) / 2) * 7}deg);z-index:{i}"
					>
						<Cover book={b} width={300} />
					</div>
				{/each}
			</div>
			<div class="text-center">
				<h2 class="text-lg font-semibold">{plural(lib.selected.size, noun)} selected</h2>
				<p class="mt-0.5 text-[13px] text-muted-foreground tabular-nums">{formatSize(lib.selectedSize)} in total</p>
			</div>
			<div class="flex flex-col gap-2">
				{#if session.isAdmin && lib.selectedAudiobookIds.length}
					<Button variant="outline" onclick={() => lib.openTransfer()}>
						<ArrowRightLeft />Copy or move {plural(lib.selectedAudiobookIds.length, "audiobook")}…
					</Button>
				{/if}
				{#if lib.selectedIds.length}
					{#if session.isAdmin}
						<Button onclick={() => lib.editSelected()}><Pencil />Edit {plural(lib.selectedIds.length, "book")}</Button>
					{/if}
					{#if platform.caps.devices}
						<Button variant="outline" onclick={() => lib.sendSelected()}><Send />Send to device</Button>
					{/if}
					{#if platform.caps.kindle}
						<Button variant="outline" onclick={() => lib.sendToKindle()}><Send />Send to Kindle</Button>
					{/if}
					{#if session.isAdmin}
						<Button variant="destructive" onclick={() => lib.askDelete()}><Trash />Delete</Button>
					{/if}
				{/if}
			</div>
		</div>
	{:else}
		<div class="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center text-muted-foreground">
			<Info class="size-6 opacity-50" />
			<p class="text-sm">Select a book to see its details</p>
		</div>
	{/if}
</aside>
