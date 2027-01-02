<script lang="ts">
	import FileAudio from "@lucide/svelte/icons/file-audio";
	import ListMusic from "@lucide/svelte/icons/list-music";
	import ScanSearch from "@lucide/svelte/icons/scan-search";
	import type { BookSummary } from "#lib/api";
	import { Button } from "#lib/components/ui/button";
	import { imports } from "#lib/stores/imports.svelte";

	let { book, chapters = 0 }: { book: BookSummary; chapters?: number } = $props();

	const format = $derived(book.audio?.format ?? "");
	const single = $derived(["M4B", "M4A"].includes(format) && book.audio?.fileCount === 1);

	function ask(kind: "convert" | "chapters") {
		if (book.audiobookId !== null) imports.question = { kind, id: book.audiobookId, title: book.title, chapters };
	}
</script>

{#if imports.can(book) && (single || format === "MP3")}
	<div class="flex flex-wrap gap-1.5">
		{#if single}
			<Button size="xs" variant="outline" onclick={() => (imports.editing = book.audiobookId)}><ListMusic />Edit chapters</Button>
			<Button size="xs" variant="ghost" onclick={() => ask("chapters")}><ScanSearch />Find chapters</Button>
		{:else}
			<Button size="xs" variant="outline" onclick={() => ask("convert")}><FileAudio />Convert to M4B</Button>
		{/if}
	</div>
{/if}
