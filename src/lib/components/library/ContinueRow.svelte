<script lang="ts">
	import BookOpen from "@lucide/svelte/icons/book-open";
	import Headphones from "@lucide/svelte/icons/headphones";
	import { formatDuration } from "#lib/format";
	import { lib } from "#lib/stores/library.svelte";
	import Cover from "./Cover.svelte";

	const MIN = 230;
	const GAP = 12;

	let width = $state(0);

	const shown = $derived(lib.continuing.slice(0, Math.max(1, Math.floor((width + GAP) / (MIN + GAP)))));
</script>

{#if shown.length}
	<section class="px-5 pt-1 pb-4 phone:px-4 phone:pt-3" aria-label="Continue">
		<div bind:clientWidth={width} class="flex" style="gap:{GAP}px">
			{#each shown as { book, audio, progress } (`${book.id}${audio}`)}
				<button
					type="button"
					class="flex min-w-0 flex-1 items-center gap-3.5 rounded-xl bg-card p-2.5 text-left outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
					onclick={() => (audio ? lib.playAudio(book) : lib.readBook(book))}
				>
					<div class="w-13 shrink-0 rounded-md shadow-md"><Cover {book} width={160} class="rounded-md" /></div>
					<div class="min-w-0 flex-1">
						<div class="line-clamp-2 text-sm leading-tight font-semibold">{book.title}</div>
						<div class="mt-0.5 truncate text-[13px] text-muted-foreground">{book.authors.join(", ") || "Unknown"}</div>
						<div class="mt-2 h-1.5 overflow-hidden rounded-full bg-foreground/15">
							<div class="h-full rounded-full bg-ribbon" style="width:{Math.round(progress * 100)}%"></div>
						</div>
						<div class="mt-1.5 flex items-center gap-1.5 text-xs font-medium tabular-nums">
							{#if audio && book.audio}
								<Headphones class="size-3.5 shrink-0" />{formatDuration((1 - progress) * book.audio.durationMs)} left
							{:else}
								<BookOpen class="size-3.5 shrink-0" />{Math.round(progress * 100)}% read
							{/if}
						</div>
					</div>
				</button>
			{/each}
		</div>
	</section>
{/if}
