<script lang="ts">
	import Bookmark from "@lucide/svelte/icons/bookmark";
	import BookmarkCheck from "@lucide/svelte/icons/bookmark-check";
	import Check from "@lucide/svelte/icons/check";
	import Download from "@lucide/svelte/icons/download";
	import ExternalLink from "@lucide/svelte/icons/external-link";
	import EyeOff from "@lucide/svelte/icons/eye-off";
	import Undo2 from "@lucide/svelte/icons/undo-2";
	import X from "@lucide/svelte/icons/x";
	import type { DiscoverItem } from "#lib/api";
	import Stars from "#lib/components/library/Stars.svelte";
	import { Button } from "#lib/components/ui/button";
	import { openLink } from "#lib/links";
	import { phone } from "#lib/phone";
	import { session } from "#lib/platform/session.svelte";
	import { sanitizeHtml } from "#lib/sanitize";
	import { discover } from "#lib/stores/discover.svelte";
	import RemoteCover from "./RemoteCover.svelte";

	let { item }: { item: DiscoverItem } = $props();

	const fetched = $derived(discover.descriptions[item.key]);
	const waiting = $derived(!item.description && item.key.startsWith("ol:") && fetched === undefined);
	const html = $derived(toHtml(item.description ?? fetched ?? ""));
	const addable = $derived(item.gutenbergId !== null && item.owned === null && session.isAdmin);
	const adding = $derived(discover.adding === item.key);
	const count = $derived(item.ratingCount ? new Intl.NumberFormat().format(item.ratingCount) : null);

	function toHtml(text: string) {
		if (/<\/?[a-z][^>]*>/i.test(text)) return sanitizeHtml(text);
		const escape = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
		const paragraphs = text.split(/\n{2,}/).map((p) => p.trim()).filter(Boolean);
		return sanitizeHtml(paragraphs.map((p) => `<p>${escape(p).replace(/\n/g, "<br>")}</p>`).join(""));
	}

	function onLinkClick(e: MouseEvent) {
		const a = (e.target as HTMLElement).closest("a");
		if (!a) return;
		e.preventDefault();
		openLink(a.href);
	}
</script>

<aside class="thin-scroll flex h-full flex-col overflow-y-auto bg-background text-sm" aria-label="Book details">
	<div class="relative isolate flex shrink-0 justify-center overflow-hidden px-6 py-7 phone:py-6">
		<div class="absolute inset-0 -z-10 scale-150 opacity-40 blur-3xl" aria-hidden="true">
			<RemoteCover {item} eager class="aspect-auto size-full" />
		</div>
		<div class="w-45 rounded-lg shadow-2xl shadow-black/40 phone:w-38">
			<RemoteCover {item} eager class="rounded-lg" />
		</div>
		{#if !phone.current}
			<Button
				variant="ghost"
				size="icon-sm"
				class="absolute top-3 right-3 bg-background/80 hover:bg-background dark:hover:bg-background"
				aria-label="Close details"
				onclick={() => discover.select(null)}
			>
				<X />
			</Button>
		{/if}
	</div>
	<div class="flex flex-col gap-5 p-5 select-text">
		<div>
			<h2 class="text-[22px] leading-tight font-bold tracking-tight text-balance">{item.title}</h2>
			<p class="mt-1 text-[13px] text-muted-foreground">{item.authors.join(", ") || "Unknown author"}</p>
			{#if item.narrators.length}
				<p class="mt-0.5 text-[13px] text-muted-foreground">Narrated by {item.narrators.join(", ")}</p>
			{/if}
			{#if item.series}
				<p class="mt-1 text-[13px] text-muted-foreground">
					{item.series}{#if item.seriesIndex !== null}&nbsp;<span class="tabular-nums">#{item.seriesIndex}</span>{/if}
				</p>
			{/if}
			<div class="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1 text-[13px] text-muted-foreground">
				{#if item.rating !== null}
					<span class="inline-flex items-center gap-1.5">
						<Stars value={Math.round(item.rating) * 2} size={14} />
						<span class="tabular-nums">{item.rating.toFixed(1)}{#if count}&nbsp;({count}){/if}</span>
					</span>
				{/if}
				{#if item.year}<span class="tabular-nums">{item.year}</span>{/if}
				<span>{item.kind === "audiobook" ? "Audiobook" : "Ebook"}</span>
			</div>
		</div>

		{#if item.owned !== null}
			<p class="flex items-center gap-2 rounded-xl bg-soft px-3 py-2.5 text-[13px] text-soft-foreground">
				<Check class="size-4 shrink-0" />This book is in your library.
			</p>
		{/if}

		{#if addable}
			<div>
				<Button class="h-11 w-full rounded-xl" variant="secondary" disabled={discover.adding !== null} onclick={() => discover.add(item)}>
					<Download />{adding ? "Adding…" : "Add to library"}
				</Button>
				<p class="mt-1.5 text-xs text-muted-foreground">A free EPUB from Project Gutenberg. It is in the public domain in the USA.</p>
			</div>
		{/if}

		{#if item.mark === "hidden" || item.owned === null}
			<div class="flex gap-2">
				{#if item.mark === "hidden"}
					<Button class="h-11 flex-1 rounded-xl" variant="secondary" onclick={() => discover.setMark(item, null)}><Undo2 />Suggest again</Button>
				{:else}
					{#if item.mark === "want"}
						<Button class="h-11 flex-1 rounded-xl bg-soft text-soft-foreground" variant="secondary" onclick={() => discover.setMark(item, null)}><BookmarkCheck />On your wishlist</Button>
					{:else}
						<Button class="h-11 flex-1 rounded-xl" onclick={() => discover.setMark(item, "want")}><Bookmark />Want to read</Button>
					{/if}
					<Button class="h-11 rounded-xl" variant="secondary" onclick={() => discover.setMark(item, "hidden")}><EyeOff />Not interested</Button>
				{/if}
			</div>
		{/if}

		{#if item.subjects.length}
			<div class="flex flex-wrap gap-1.5">
				{#each item.subjects as subject (subject)}
					<span class="rounded-full bg-secondary px-2.5 py-0.5 text-xs font-medium text-secondary-foreground">{subject}</span>
				{/each}
			</div>
		{/if}

		{#if html}
			<div class="comments text-[13px] leading-relaxed text-foreground/90" onclick={onLinkClick} role="presentation">
				{@html html}
			</div>
		{:else if waiting}
			<div class="space-y-2">
				<div class="h-3 w-full animate-pulse rounded bg-muted"></div>
				<div class="h-3 w-11/12 animate-pulse rounded bg-muted"></div>
				<div class="h-3 w-2/3 animate-pulse rounded bg-muted"></div>
			</div>
		{/if}

		{#if item.links.length}
			<section>
				<h3 class="mb-2 text-sm font-semibold">Find it</h3>
				<ul class="space-y-1">
					{#each item.links as link (link.url)}
						<li>
							<button
								type="button"
								class="flex w-full items-center gap-2 rounded-lg bg-card px-3 py-2 text-left text-[13px] outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
								onclick={() => openLink(link.url)}
							>
								<span class="min-w-0 flex-1 truncate">{link.label}</span>
								<ExternalLink class="size-3.5 shrink-0 text-muted-foreground" />
							</button>
						</li>
					{/each}
				</ul>
			</section>
		{/if}
	</div>
</aside>
