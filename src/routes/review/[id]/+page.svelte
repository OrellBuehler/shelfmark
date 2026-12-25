<script lang="ts">
	import { page } from "$app/state";
	import ReviewView from "#lib/review/ReviewView.svelte";
</script>

{#key page.params.id}
	<ReviewView id={Number(page.params.id)} />
{/key}
