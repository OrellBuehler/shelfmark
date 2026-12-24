<script lang="ts">
	import Clock from "@lucide/svelte/icons/clock";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
	import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
	import X from "@lucide/svelte/icons/x";
	import { Button } from "#lib/components/ui/button";
	import * as Popover from "#lib/components/ui/popover";
	import { Progress } from "#lib/components/ui/progress";
	import { formatSize, plural } from "#lib/format";
	import { phone } from "#lib/phone";
	import { downloads, phaseLabel } from "#lib/stores/downloads.svelte";
	import { cn } from "#lib/utils";

	let { rail }: { rail: boolean } = $props();

	let open = $state(false);

	const current = $derived(downloads.current);
	const progress = $derived(downloads.progress);
	const sized = $derived(!!progress && (progress.phase === "downloading" || progress.phase === "decrypting") && progress.total > 0);
	const title = $derived.by(() => {
		if (!downloads.busy) return `${plural(downloads.failed.length, "download")} failed`;
		if (downloads.cancelling) return "Cancelling downloads";
		const step = progress?.phase === "decrypting" ? "Converting" : progress?.phase === "finishing" ? "Finishing" : "Downloading";
		return downloads.total > 1 ? `${step} ${downloads.position} of ${downloads.total}` : step;
	});
	const tail = $derived(current && downloads.percent !== null && progress?.phase === "downloading" ? `${downloads.percent}%` : null);

	$effect(() => {
		if (!downloads.visible) open = false;
	});

	$effect(() => {
		if (open) downloads.dismissReport();
	});
</script>

{#snippet icon()}
	{#if downloads.busy}<LoaderCircle class="size-3.5 shrink-0 animate-spin text-muted-foreground" />{:else}<TriangleAlert class="size-3.5 shrink-0" />{/if}
{/snippet}

{#if downloads.visible}
	<Popover.Root bind:open>
		<Popover.Trigger>
			{#snippet child({ props })}
				<button
					{...props}
					type="button"
					aria-live="off"
					aria-label={rail ? title : undefined}
					title={rail ? title : undefined}
					class={cn(
						"min-w-0 rounded-lg text-left tabular-nums outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring",
						rail ? "flex size-10 items-center justify-center" : "px-2 py-1.5 phone:px-1",
						!downloads.busy && "text-destructive"
					)}
				>
					{#if rail}
						{@render icon()}
					{:else}
						<span class="flex items-center gap-2">
							{@render icon()}
							<span class="min-w-0 flex-1 truncate font-medium">{title}</span>
							{#if tail && !downloads.cancelling}<span class="shrink-0 text-xs text-muted-foreground">{tail}</span>{/if}
						</span>
						{#if current && !phone.current}
							<Progress value={downloads.percent ?? 0} class={cn("mt-2 mb-1", downloads.percent === null && "animate-pulse")} aria-label="Download progress" />
						{/if}
					{/if}
				</button>
			{/snippet}
		</Popover.Trigger>
		<Popover.Content side={phone.current ? "top" : "right"} align="end" collisionPadding={10} class="w-96 max-w-[calc(100vw-1.25rem)] gap-3 p-3">
			<div class="flex items-center gap-2">
				<h3 class="text-sm font-semibold">Downloads</h3>
				{#if downloads.busy && downloads.total > 1}
					<span class="text-xs text-muted-foreground tabular-nums">{downloads.position} of {downloads.total}</span>
				{/if}
				{#if downloads.busy}
					<Button class="ml-auto" size="xs" variant="outline" disabled={downloads.cancelling} onclick={() => downloads.cancel()}>
						{downloads.cancelling ? "Cancelling" : "Cancel"}
					</Button>
				{/if}
			</div>

			<ul class="thin-scroll -mx-1 max-h-72 space-y-1.5 overflow-y-auto px-1">
				{#if current}
					<li class="space-y-1.5 rounded-md border bg-muted/40 p-2.5">
						<div class="flex items-baseline gap-2">
							<span class="min-w-0 flex-1 truncate text-[13px] font-medium" title={current.title}>{current.title}</span>
							{#if sized && progress}
								<span class="shrink-0 text-xs text-muted-foreground tabular-nums">{formatSize(progress.done)} of {formatSize(progress.total)}</span>
							{/if}
						</div>
						<Progress
							value={downloads.percent ?? 0}
							class={cn(downloads.percent === null && "animate-pulse")}
							aria-label={`Download progress for ${current.title}`}
						/>
						<p class="flex items-center gap-1.5 text-xs text-muted-foreground">
							<LoaderCircle class="size-3 shrink-0 animate-spin" />
							<span role="status">{downloads.cancelling ? "Cancelling" : phaseLabel(progress)}</span>
						</p>
					</li>
				{/if}
				{#each downloads.queued as item (item.id)}
					<li class="flex items-center gap-2 rounded-md border bg-card py-1 pr-1 pl-2.5">
						<Clock class="size-3.5 shrink-0 text-muted-foreground" />
						<span class="min-w-0 flex-1 truncate text-[13px]" title={item.title}>{item.title}</span>
						<span class="shrink-0 text-xs text-muted-foreground">Waiting</span>
						<Button
							variant="ghost"
							size="icon-xs"
							aria-label={`Remove ${item.title} from the queue`}
							title="Remove from the queue"
							onclick={() => downloads.remove(item.id)}
						>
							<X />
						</Button>
					</li>
				{/each}
				{#each downloads.failed as item (item.id)}
					<li class="rounded-md border border-destructive/30 bg-destructive/5 px-2.5 py-1.5">
						<div class="flex items-center gap-2">
							<TriangleAlert class="size-3.5 shrink-0 text-destructive" />
							<span class="min-w-0 flex-1 truncate text-[13px] font-medium" title={item.title}>{item.title}</span>
							<Button size="xs" variant="outline" aria-label={`Retry ${item.title}`} onclick={() => downloads.retry(item.id)}>
								<RotateCcw />Retry
							</Button>
						</div>
						{#if item.message}<p class="mt-1 text-xs text-muted-foreground">{item.message}</p>{/if}
					</li>
				{/each}
			</ul>

			{#if downloads.finished.length || downloads.failed.length}
				<div class="flex items-center gap-2 text-xs text-muted-foreground">
					{#if downloads.finished.length}
						<span class="tabular-nums">{downloads.finished.length.toLocaleString()} finished</span>
					{/if}
					{#if downloads.failed.length}
						<div class="ml-auto flex gap-1.5">
							{#if downloads.failed.length > 1}
								<Button size="xs" variant="outline" onclick={() => downloads.retryAll()}><RotateCcw />Retry all</Button>
							{/if}
							<Button size="xs" variant="ghost" onclick={() => downloads.dismiss()}>Dismiss</Button>
						</div>
					{/if}
				</div>
			{/if}
		</Popover.Content>
	</Popover.Root>
{/if}
