<script lang="ts">
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import SearchX from "@lucide/svelte/icons/search-x";
	import type { BookPassage, InsideBook } from "#lib/api";
	import { plural } from "#lib/format";
	import { inside } from "#lib/stores/inside.svelte";
	import { lib } from "#lib/stores/library.svelte";
	import Cover from "./Cover.svelte";

	const SHOWN = 3;

	let el = $state<HTMLDivElement | null>(null);

	const found = $derived(inside.found);

	$effect(() => {
		void lib.info?.path;
		inside.search(lib.text);
	});

	$effect(() => () => inside.stop());

	$effect(() => {
		void inside.asked;
		if (el) el.scrollTop = inside.scrollTop;
	});

	function shown(book: InsideBook) {
		return inside.open.has(book.book.id) ? book.passages : book.passages.slice(0, SHOWN);
	}

	function place(book: InsideBook, passage: BookPassage) {
		if (book.format === "PDF") return `Page ${passage.locator.href}`;
		return `${Math.round(passage.locator.locations.totalProgression * 100)}%`;
	}
</script>

{#snippet reading(left: number)}
	<p class="flex items-center gap-2 text-[13px] text-muted-foreground">
		<LoaderCircle class="size-4 shrink-0 animate-spin" />{plural(left, "book")} still to be read. More passages can turn up.
	</p>
{/snippet}

{#if inside.failed}
	<div class="flex size-full flex-col items-center justify-center gap-1 p-8 text-center">
		<h2 class="text-base font-semibold">Could not search inside the books</h2>
		<p class="max-w-sm text-sm text-muted-foreground">{inside.failed}</p>
	</div>
{:else if !found}
	<div class="flex size-full items-center justify-center"><LoaderCircle class="size-5 animate-spin text-muted-foreground" /></div>
{:else if !found.books.length && lib.text.trim().length < 3}
	<p class="flex size-full items-center justify-center p-8 text-center text-sm text-muted-foreground">Type a sentence or a few words from the book.</p>
{:else if !found.books.length}
	<div class="flex size-full flex-col items-center justify-center gap-3 p-8 text-center">
		<div class="flex size-12 items-center justify-center rounded-full bg-muted"><SearchX class="size-5 text-muted-foreground" /></div>
		<div>
			<h2 class="text-base font-semibold">No passages found</h2>
			<p class="mt-1 max-w-sm text-sm text-muted-foreground">
				No book has these words in its text.
				{#if found.unread}
					{plural(found.unread, "book")} without an EPUB or a PDF with text cannot be searched.
				{/if}
			</p>
		</div>
		{#if found.left}{@render reading(found.left)}{/if}
	</div>
{:else}
	<div bind:this={el} onscroll={(e) => (inside.scrollTop = e.currentTarget.scrollTop)} class="thin-scroll size-full overflow-y-auto">
		<div class="mx-auto flex max-w-3xl flex-col gap-3 px-5 pt-1 pb-6 phone:px-3 phone:pt-3">
			{#if found.left}{@render reading(found.left)}{/if}
			{#if found.closest}
				<p class="text-[13px] text-muted-foreground">No passage has all of these words. These come closest.</p>
			{/if}
			{#each found.books as book (book.book.id)}
				<section class="flex gap-4 rounded-xl bg-card p-3.5 phone:gap-3 phone:p-3" aria-label={book.book.title}>
					<div class="w-14 shrink-0 phone:w-11"><Cover book={book.book} width={160} class="shadow-md" /></div>
					<div class="min-w-0 flex-1">
						<h2 class="truncate text-sm font-semibold">{book.book.title}</h2>
						<p class="truncate text-[13px] text-muted-foreground">{book.book.authors.join(", ") || "Unknown"}</p>
						<ul class="mt-2 -ml-2.5 flex flex-col">
							{#each shown(book) as passage, i (i)}
								<li>
									<button
										type="button"
										class="w-full rounded-lg px-2.5 py-2 text-left outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
										onclick={() => lib.readPassage(book, passage)}
									>
										<span class="flex gap-3 text-xs text-muted-foreground">
											<span class="min-w-0 flex-1 truncate">{passage.chapter ?? ""}</span>
											<span class="shrink-0 tabular-nums">{place(book, passage)}</span>
										</span>
										<span class="mt-0.5 block font-serif text-[15px] leading-snug">
											{passage.before}<mark class="rounded-sm bg-soft px-0.5 text-soft-foreground">{passage.text}</mark>{passage.after}
										</span>
									</button>
								</li>
							{/each}
						</ul>
						{#if book.passages.length > shown(book).length}
							<button
								type="button"
								class="mt-1 rounded text-[13px] font-medium text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
								onclick={() => inside.expand(book.book.id)}
							>
								Show {(book.passages.length - SHOWN).toLocaleString()} more
							</button>
						{/if}
					</div>
				</section>
			{/each}
			{#if found.more}
				<p class="text-center text-[13px] text-muted-foreground">There are more passages. Add a word to narrow them down.</p>
			{/if}
		</div>
	</div>
{/if}
