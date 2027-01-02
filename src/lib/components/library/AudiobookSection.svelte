<script lang="ts">
	import ArrowRightLeft from "@lucide/svelte/icons/arrow-right-left";
	import Cloud from "@lucide/svelte/icons/cloud";
	import Download from "@lucide/svelte/icons/download";
	import ExternalLink from "@lucide/svelte/icons/external-link";
	import FolderOpen from "@lucide/svelte/icons/folder-open";
	import Play from "@lucide/svelte/icons/play";
	import Unlink from "@lucide/svelte/icons/unlink";
	import type { BookSummary } from "#lib/api";
	import { Button } from "#lib/components/ui/button";
	import { formatDuration, formatSize, plural } from "#lib/format";
	import { platform } from "#lib/platform";
	import { session } from "#lib/platform/session.svelte";
	import { downloads } from "#lib/stores/downloads.svelte";
	import { lib } from "#lib/stores/library.svelte";
	import { cn } from "#lib/utils";
	import AudiobookTools from "./AudiobookTools.svelte";
	import DownloadStatus from "./DownloadStatus.svelte";

	let { summary }: { summary: BookSummary } = $props();

	const a = $derived(summary.audio);
	const playable = $derived(a?.state === "present");
	const remote = $derived(a?.state === "remote");
	const download = $derived(summary.audiobookId === null ? null : (downloads.byId.get(summary.audiobookId) ?? null));
	const downloading = $derived(!!download && download.state !== "failed");
</script>

{#if a}
	<section>
		<h3 class="mb-2 text-sm font-semibold">Audiobook</h3>
		<div class="space-y-3 rounded-md border bg-card p-3">
			<dl class="grid grid-cols-[88px_1fr] gap-x-3 gap-y-1.5 text-[13px]">
				{#if a.narrators.length}
					<dt class="text-muted-foreground">Narrator</dt>
					<dd class="min-w-0">
						{#each a.narrators as n, i (n)}
							{#if i > 0}<span class="mr-1">,</span>{/if}<button
								type="button"
								class="rounded-sm underline-offset-2 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
								onclick={() => lib.addFilter(`narrators:"=${n}"`)}>{n}</button
							>
						{/each}
					</dd>
				{/if}
				<dt class="text-muted-foreground">Length</dt>
				<dd class="tabular-nums">{formatDuration(a.durationMs)}</dd>
				{#if !remote}
					<dt class="text-muted-foreground">Format</dt>
					<dd class="tabular-nums"><span class="uppercase">{a.format}</span> · {formatSize(a.size)}</dd>
					<dt class="text-muted-foreground">Files</dt>
					<dd class="tabular-nums">{a.fileCount.toLocaleString()}</dd>
				{/if}
			</dl>
			{#if a.state === "missing"}
				<p class="text-xs text-muted-foreground">
					The audio files were not found at the last scan. Connect the drive or folder and scan again.
				</p>
			{:else if remote}
				{#if download?.state === "failed"}
					<DownloadStatus id={summary.audiobookId} part="note" class="px-2.5 py-1.5" />
				{:else if downloading}
					<DownloadStatus id={summary.audiobookId} part="action" />
				{:else}
					<p class="flex items-center gap-2 text-[13px]">
						<Cloud class="size-4 shrink-0 text-primary" />In your Audible library, not downloaded
					</p>
				{/if}
			{/if}
			{#if a.count > 1}
				<p class="text-xs text-muted-foreground">{plural(a.count, "audiobook")} are linked to this ebook. The first is shown.</p>
			{/if}
			<AudiobookTools book={summary} />
			<div class={cn("flex gap-2", downloading && "justify-end")}>
				{#if remote}
					{#if !downloading}
						<Button size="sm" class="flex-1" disabled={summary.audiobookId === null} onclick={() => lib.downloadAudio(summary)}>
							<Download />{download?.state === "failed" ? "Try again" : "Download"}
						</Button>
					{/if}
					<Button
						variant="outline"
						size="icon-sm"
						aria-label="Open on Audible"
						title="Open on Audible"
						disabled={!a.asin}
						onclick={() => lib.openOnAudible(summary)}
					>
						<ExternalLink />
					</Button>
				{:else}
					<Button size="sm" class="flex-1" disabled={!playable} onclick={() => lib.playAudio(summary)}>
						<Play />Play
					</Button>
					<Button
						variant="outline"
						size="icon-sm"
						aria-label={platform.caps.externalPlayer ? "Open in another player" : "Download audiobook"}
						title={platform.caps.externalPlayer ? "Open in another player" : "Download audiobook"}
						disabled={!playable}
						onclick={() => lib.openAudioExternally(summary)}
					>
						{#if platform.caps.externalPlayer}<ExternalLink />{:else}<Download />{/if}
					</Button>
					{#if platform.caps.revealInFolder}
						<Button
							variant="outline"
							size="icon-sm"
							aria-label="Show audiobook in folder"
							title="Show audiobook in folder"
							disabled={!playable}
							onclick={() => lib.showAudioInFolder(summary)}
						>
							<FolderOpen />
						</Button>
					{/if}
					{#if session.isAdmin}
						<Button
							variant="outline"
							size="icon-sm"
							aria-label="Copy or move audiobook"
							title="Copy or move…"
							disabled={summary.audiobookId === null}
							onclick={() => summary.audiobookId !== null && lib.openTransfer([summary.audiobookId])}
						>
							<ArrowRightLeft />
						</Button>
					{/if}
				{/if}
				{#if session.isAdmin}
					<Button
						variant="outline"
						size="sm"
						disabled={summary.audiobookId === null}
						onclick={() => summary.audiobookId !== null && lib.unlinkAudio(summary.audiobookId, summary.id)}
					>
						<Unlink />Unlink
					</Button>
				{/if}
			</div>
		</div>
	</section>
{/if}
