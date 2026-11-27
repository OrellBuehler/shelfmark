<script lang="ts">
	import BookHeadphones from "@lucide/svelte/icons/book-headphones";
	import Cloud from "@lucide/svelte/icons/cloud";
	import Clock from "@lucide/svelte/icons/clock";
	import HeadphoneOff from "@lucide/svelte/icons/headphone-off";
	import Headphones from "@lucide/svelte/icons/headphones";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import type { BookSummary } from "#lib/api";
	import { downloads } from "#lib/stores/downloads.svelte";
	import { cn } from "#lib/utils";

	let {
		book,
		overlay = false,
		class: className
	}: { book: Pick<BookSummary, "kind" | "audio" | "audiobookId">; overlay?: boolean; class?: string } = $props();

	const only = $derived(book.kind === "audiobook");
	const missing = $derived(book.audio?.state === "missing");
	const remote = $derived(book.audio?.state === "remote");
	const queue = $derived(remote && book.audiobookId !== null ? downloads.byId.get(book.audiobookId)?.state : undefined);
	const title = $derived(
		missing
			? "Audiobook files are missing"
			: queue === "running"
				? "Downloading from Audible"
				: queue === "queued"
					? "Waiting to download"
					: remote
						? "In your Audible library, not downloaded"
						: only
							? "Audiobook only"
							: "Ebook and audiobook"
	);
	const tone = $derived(
		remote
			? overlay
				? "bg-sky-500/90 text-white shadow-sm"
				: "bg-sky-500/15 text-sky-700 dark:text-sky-300"
			: missing
				? overlay
					? "bg-black/45 text-white/55"
					: "bg-muted text-muted-foreground"
				: only
					? "bg-brand text-brand-foreground"
					: overlay
						? "bg-white/90 text-neutral-900 shadow-sm"
						: "bg-secondary text-secondary-foreground"
	);
</script>

{#if book.audio}
	<span
		class={cn("inline-flex size-5 shrink-0 items-center justify-center rounded-full backdrop-blur-sm", tone, className)}
		{title}
		role="img"
		aria-label={title}
	>
		{#if queue === "running"}
			<LoaderCircle class="size-3 animate-spin" />
		{:else if queue === "queued"}
			<Clock class="size-3" />
		{:else if remote}
			<Cloud class="size-3" />
		{:else if missing}
			<HeadphoneOff class="size-3" />
		{:else if only}
			<Headphones class="size-3" />
		{:else}
			<BookHeadphones class="size-3" />
		{/if}
	</span>
{/if}
