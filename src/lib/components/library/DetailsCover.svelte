<script lang="ts">
	import type { ComponentProps } from "svelte";
	import Cover from "./Cover.svelte";

	let { book }: { book: ComponentProps<typeof Cover>["book"] } = $props();
</script>

<div class="relative isolate flex shrink-0 justify-center overflow-hidden px-6 py-7 phone:py-6">
	<div class="absolute inset-0 -z-10 scale-150 opacity-40 blur-3xl" aria-hidden="true">
		<Cover {book} width={600} eager class="aspect-auto size-full" />
	</div>
	<div class="w-45 rounded-lg shadow-2xl shadow-black/40 phone:w-38">
		<Cover {book} width={600} eager class="rounded-lg" />
	</div>
</div>
