<script lang="ts">
	import CircleCheck from "@lucide/svelte/icons/circle-check";
	import Clock from "@lucide/svelte/icons/clock";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
	import { Button } from "#lib/components/ui/button";
	import { Progress } from "#lib/components/ui/progress";
	import { formatSize } from "#lib/format";
	import { downloads, phaseLabel } from "#lib/stores/downloads.svelte";
	import { cn } from "#lib/utils";

	let { id, part, class: className }: { id: number | null; part: "action" | "note"; class?: string } = $props();

	const item = $derived(id === null ? null : (downloads.byId.get(id) ?? null));
	const progress = $derived(downloads.progress);
	const sized = $derived(!!progress && (progress.phase === "downloading" || progress.phase === "decrypting") && progress.total > 0);
</script>

{#if part === "action" && item?.state === "running"}
	<div class={cn("min-w-0 space-y-1.5 rounded-md border bg-muted/40 px-3 py-2", className)}>
		<div class="flex items-center gap-2 text-[13px]">
			<LoaderCircle class="size-3.5 shrink-0 animate-spin" />
			<span class="min-w-0 truncate font-medium" role="status">{downloads.cancelling ? "Cancelling" : phaseLabel(progress)}</span>
			{#if downloads.total > 1}
				<span class="ml-auto shrink-0 text-xs text-muted-foreground tabular-nums">{downloads.position} of {downloads.total}</span>
			{/if}
		</div>
		<Progress value={downloads.percent ?? 0} class={cn(downloads.percent === null && "animate-pulse")} aria-label="Download progress" />
		<div class="flex items-center gap-2">
			<span class="min-w-0 truncate text-xs text-muted-foreground tabular-nums">
				{#if sized && progress}{formatSize(progress.done)} of {formatSize(progress.total)}{:else if downloads.folder}Saving to {downloads.folder}{/if}
			</span>
			<Button
				class="ml-auto"
				size="xs"
				variant="ghost"
				disabled={downloads.cancelling}
				title={downloads.total > 1 ? "Cancel this download and the ones waiting" : "Cancel the download"}
				onclick={() => downloads.cancel()}
			>
				{downloads.cancelling ? "Cancelling" : "Cancel"}
			</Button>
		</div>
	</div>
{:else if part === "action" && item?.state === "queued"}
	<div class={cn("flex min-w-0 items-center gap-2 rounded-md border bg-muted/40 py-1.5 pr-1.5 pl-3 text-[13px]", className)} role="status">
		<Clock class="size-3.5 shrink-0 text-muted-foreground" />
		<span class="min-w-0 flex-1 truncate font-medium">Waiting to download</span>
		<Button size="xs" variant="ghost" onclick={() => id !== null && downloads.remove(id)}>Remove</Button>
	</div>
{:else if part === "action" && item?.state === "done"}
	<div class={cn("flex min-w-0 items-center gap-2 rounded-md border bg-muted/40 px-3 py-2 text-[13px]", className)} role="status">
		<CircleCheck class="size-3.5 shrink-0 text-primary" />
		<span class="min-w-0 truncate font-medium">Downloaded</span>
	</div>
{:else if part === "note" && item?.state === "failed"}
	<p class={cn("flex items-start gap-2 rounded-md border border-destructive/30 bg-destructive/5 px-3 py-2 text-[13px]", className)}>
		<TriangleAlert class="mt-0.5 size-4 shrink-0 text-destructive" />
		<span class="min-w-0">
			<span class="block font-medium">Download failed</span>
			<span class="block text-xs text-muted-foreground">{item.message}</span>
		</span>
	</p>
{/if}
