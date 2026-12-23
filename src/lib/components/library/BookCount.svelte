<script lang="ts">
	import { plural } from "#lib/format";
	import { lib } from "#lib/stores/library.svelte";
</script>

<span class="tabular-nums">
	{#if lib.audiobooksExist}
		{#if lib.scope !== "audiobooks"}{plural(lib.counts.books, "book")}{/if}{#if lib.scope === "all"}{" · "}{/if}{#if lib.scope !== "ebooks"}{plural(lib.counts.audiobooks, "audiobook")}{#if lib.counts.remote}{" · "}{lib.counts.remote.toLocaleString()} not downloaded{/if}{/if}
	{:else}
		{plural(lib.books.length, "book")}
	{/if}{#if (lib.query || lib.statusFilter) && lib.totalBooks > lib.books.length && lib.scope !== "all"}<span class="ml-1 opacity-70">of {lib.totalBooks.toLocaleString()}</span>{/if}
</span>
