<script lang="ts" module>
	let query = $state("");
</script>

<script lang="ts">
	import Copy from "@lucide/svelte/icons/copy";
	import Search from "@lucide/svelte/icons/search";
	import Trash2 from "@lucide/svelte/icons/trash-2";
	import X from "@lucide/svelte/icons/x";
	import { onMount } from "svelte";
	import { toast } from "svelte-sonner";
	import { api, type Annotation, type BookSummary, type MarkedBook } from "#lib/api";
	import Cover from "#lib/components/library/Cover.svelte";
	import IconButton from "#lib/components/library/IconButton.svelte";
	import { errorMessage, formatDate, plural } from "#lib/format";
	import * as sync from "#lib/reader/sync";
	import { colorValue } from "#lib/reader/themes";
	import { lib } from "#lib/stores/library.svelte";

	let books = $state.raw<MarkedBook[] | null>(null);
	let today = $state<string | null>(null);
	let failed = $state<string | null>(null);

	const words = $derived(fold(query).split(/\s+/).filter(Boolean));
	const shown = $derived.by(() => {
		if (!books || !words.length) return books ?? [];
		return books
			.map(({ book, marks }) => ({ book, marks: marks.filter((mark) => matches(book, mark)) }))
			.filter(({ marks }) => marks.length);
	});
	const count = $derived(shown.reduce((sum, { marks }) => sum + marks.length, 0));
	const daily = $derived.by(() => {
		if (!today || words.length) return null;
		for (const { book, marks } of books ?? []) {
			const mark = marks.find((m) => m.id === today);
			if (mark) return { book, mark };
		}
		return null;
	});

	function fold(text: string) {
		return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
	}

	function matches(book: BookSummary, mark: Annotation) {
		const text = fold([mark.text, mark.note, mark.chapter, book.title, ...book.authors].filter(Boolean).join(" "));
		return words.every((word) => text.includes(word));
	}

	async function load() {
		try {
			await sync.send();
			const [found, { compare }] = await Promise.all([api.highlights(), import("foliate-js/epubcfi.js")]);
			for (const { marks } of found.books)
				marks.sort((a, b) => {
					try {
						return compare(a.position, b.position);
					} catch {
						return 0;
					}
				});
			books = found.books;
			today = found.today;
			failed = null;
		} catch (e) {
			failed = errorMessage(e);
		}
	}

	onMount(load);

	async function copy(book: BookSummary, mark: Annotation) {
		try {
			await navigator.clipboard.writeText(`“${mark.text?.trim() || mark.note}”\n\n${[book.title, ...book.authors].join(", ")}`);
			toast.success("Copied");
		} catch (e) {
			toast.error(errorMessage(e));
		}
	}

	function remove(mark: Annotation) {
		books = (books ?? [])
			.map(({ book, marks }) => ({ book, marks: marks.filter((m) => m.id !== mark.id) }))
			.filter(({ marks }) => marks.length);
		sync.addAnnotation(mark, true);
		toast.success("Deleted the highlight", {
			action: {
				label: "Undo",
				onClick: () => {
					sync.addAnnotation(mark);
					void load();
				}
			}
		});
	}
</script>

{#snippet quote(book: BookSummary, mark: Annotation)}
	<li class="group/mark relative">
		<button
			type="button"
			class="flex w-full gap-3 rounded-lg py-2.5 pr-20 pl-2 text-left outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
			onclick={() => lib.readBook(book, undefined, mark.position)}
		>
			<span class="w-1 shrink-0 rounded-full" style:background={mark.kind === "highlight" ? colorValue(mark.color) : "var(--ribbon)"}></span>
			<span class="min-w-0 flex-1">
				{#if mark.text}
					<span class="line-clamp-6 text-sm leading-relaxed wrap-break-word">{mark.text}</span>
				{/if}
				{#if mark.note}
					<span class="mt-1 line-clamp-4 text-sm wrap-break-word text-muted-foreground italic">{mark.note}</span>
				{/if}
				<span class="mt-1 block truncate text-xs text-muted-foreground">
					{[mark.chapter, formatDate(mark.created)].filter(Boolean).join(" · ")}
				</span>
			</span>
		</button>
		<span class="absolute top-1.5 right-1.5 flex opacity-0 transition-opacity group-focus-within/mark:opacity-100 group-hover/mark:opacity-100 pointer-coarse:opacity-100">
			<IconButton label="Copy" icon={Copy} onclick={() => copy(book, mark)} />
			<IconButton label="Delete" icon={Trash2} class="hover:text-destructive" onclick={() => remove(mark)} />
		</span>
	</li>
{/snippet}

<div class="thin-scroll h-full overflow-y-auto">
	<div class="mx-auto max-w-4xl space-y-8 p-4 sm:p-8">
		<div class="flex flex-wrap items-center gap-3">
			<div class="min-w-48 flex-1">
				<h1 class="text-2xl font-bold tracking-tight">Highlights</h1>
				<p class="mt-1 text-[13px] text-muted-foreground">
					{#if books?.length}
						{plural(count, "highlight")} from {plural(shown.length, "book")}
					{:else}
						What you mark and note in your books
					{/if}
				</p>
			</div>
			{#if books?.length}
				<div class="relative flex w-full items-center sm:w-80">
					<Search class="pointer-events-none absolute left-3 size-4 text-muted-foreground" />
					<input
						bind:value={query}
						onkeydown={(e) => e.key === "Escape" && (query = "")}
						placeholder="Search highlights and notes"
						aria-label="Search highlights and notes"
						spellcheck="false"
						autocomplete="off"
						class="h-10 w-full min-w-0 rounded-lg border border-transparent bg-card pr-10 pl-10 text-sm outline-none select-text placeholder:text-muted-foreground focus-visible:border-ring focus-visible:bg-background focus-visible:ring-3 focus-visible:ring-ring/30"
					/>
					{#if query}
						<span class="absolute right-1"><IconButton label="Clear search" icon={X} onclick={() => (query = "")} /></span>
					{/if}
				</div>
			{/if}
		</div>

		{#if failed}
			<p class="text-sm text-destructive">{failed}</p>
		{:else if books && !books.length}
			<p class="py-16 text-center text-sm text-muted-foreground">
				Select text in a book to highlight it or add a note. Everything you mark shows up here.
			</p>
		{:else if books && !shown.length}
			<p class="py-16 text-center text-sm text-muted-foreground">No highlight or note matches “{query.trim()}”.</p>
		{/if}

		{#if daily}
			<section aria-label="Highlight of the day">
				<button
					type="button"
					class="flex w-full gap-5 rounded-2xl bg-soft p-5 text-left text-soft-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring"
					onclick={() => lib.readBook(daily.book, undefined, daily.mark.position)}
				>
					<span class="min-w-0 flex-1">
						<span class="block text-xs font-semibold">Highlight of the day</span>
						<span class="mt-2 line-clamp-6 font-serif text-lg leading-relaxed wrap-break-word text-foreground">“{daily.mark.text?.trim()}”</span>
						{#if daily.mark.note}
							<span class="mt-2 line-clamp-3 text-sm wrap-break-word italic">{daily.mark.note}</span>
						{/if}
						<span class="mt-3 block text-xs">
							{[daily.book.title, daily.book.authors.join(", "), formatDate(daily.mark.created)].filter(Boolean).join(" · ")}
						</span>
					</span>
					<span class="w-16 shrink-0 self-center sm:w-20"><Cover book={daily.book} width={160} /></span>
				</button>
			</section>
		{/if}

		{#each shown as { book, marks } (book.id)}
			<section aria-label={book.title} class="[contain-intrinsic-size:auto_20rem] [content-visibility:auto]">
				<button
					type="button"
					class="flex max-w-full items-center gap-3 rounded-lg p-1 pr-3 text-left outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
					onclick={() => lib.readBook(book)}
				>
					<span class="w-9 shrink-0"><Cover {book} width={80} /></span>
					<span class="min-w-0">
						<span class="block truncate text-sm font-semibold">{book.title}</span>
						<span class="block truncate text-xs text-muted-foreground">{book.authors.join(", ")}</span>
					</span>
				</button>
				<ul class="mt-2 space-y-0.5">
					{#each marks as mark (mark.id)}
						{@render quote(book, mark)}
					{/each}
				</ul>
			</section>
		{/each}
	</div>
</div>
