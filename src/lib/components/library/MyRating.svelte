<script lang="ts">
	import type { BookSummary } from "#lib/api";
	import { lib } from "#lib/stores/library.svelte";
	import Stars from "./Stars.svelte";

	let { book }: { book: BookSummary } = $props();
</script>

<span class="text-muted-foreground">My rating</span>
<Stars
	value={book.myRating ?? null}
	size={16}
	label="My rating"
	onchange={(r) => lib.setBookStatus(book.id, { myRating: r || null })}
	class="-ml-0.5"
/>
