<script lang="ts">
	import BookOpen from "@lucide/svelte/icons/book-open";
	import Check from "@lucide/svelte/icons/check";
	import Pause from "@lucide/svelte/icons/pause";

	let { status, size }: { status: string | null; size: number } = $props();

	const Icon = $derived(status === "complete" ? Check : status === "abandoned" ? Pause : BookOpen);
</script>

<span class="absolute right-0 bottom-0 flex items-center justify-center rounded-full border-black bg-white" style="width:{size}px;height:{size}px;border-width:{Math.max(1, Math.round(size / 23))}px">
	<Icon size={size * 0.62} strokeWidth={size / 13} absoluteStrokeWidth color="#000" />
</span>
