<script lang="ts">
	import ChevronDown from "@lucide/svelte/icons/chevron-down";
	import { errorMessage, formatTimestamp } from "#lib/format";
	import { kindle, type DeviceSync } from "#lib/kindle";
	import { cn } from "#lib/utils";

	let { id, last }: { id: number; last: DeviceSync } = $props();

	let open = $state(false);
	let syncs = $state.raw<DeviceSync[] | null>(null);
	let error = $state("");

	const device = $derived(id);
	const at = $derived(last.at);

	$effect(() => {
		if (!open) return;
		void at;
		let stale = false;
		error = "";
		kindle.syncs(device).then(
			(found) => {
				if (!stale) syncs = found.syncs;
			},
			(e) => {
				if (!stale) error = errorMessage(e);
			}
		);
		return () => {
			stale = true;
		};
	});

	function counts(s: DeviceSync) {
		const parts = [
			s.received ? `${s.received.toLocaleString()} new` : "",
			s.removed ? `${s.removed.toLocaleString()} removed` : "",
			s.failed ? `${s.failed.toLocaleString()} failed` : ""
		].filter(Boolean);
		return parts.join(", ") || "Nothing new";
	}
</script>

{#snippet result(s: DeviceSync)}
	{#if s.ok}
		<span class={cn(s.failed > 0 && "text-destructive")}>{counts(s)}</span>
	{:else}
		<span class="text-destructive">{s.error || "Sync failed"}</span>
	{/if}
{/snippet}

<div class="border-t pt-2">
	<button
		type="button"
		class="flex w-full items-start gap-1.5 rounded py-1 text-left text-[13px] outline-none focus-visible:ring-2 focus-visible:ring-ring"
		aria-expanded={open}
		onclick={() => (open = !open)}
	>
		<ChevronDown class={cn("mt-0.5 size-4 shrink-0 transition-transform", !open && "-rotate-90")} />
		<span class="line-clamp-3 min-w-0 flex-1 break-words">
			<span class="font-medium">Last sync</span>
			<span class="text-muted-foreground">{formatTimestamp(last.at)} ·</span>
			{@render result(last)}
		</span>
	</button>
	{#if open}
		{#if error}
			<p class="py-1 pl-5.5 text-xs text-destructive" role="alert">{error}</p>
		{:else if !syncs}
			<div class="ml-5.5 h-6 animate-pulse rounded bg-muted"></div>
		{:else if !syncs.length}
			<p class="py-1 pl-5.5 text-xs text-muted-foreground">No syncs on record.</p>
		{:else}
			<ul class="thin-scroll ml-5.5 max-h-56 divide-y overflow-y-auto text-xs" aria-label="Recent syncs">
				{#each syncs as s}
					<li class="flex flex-wrap gap-x-3 py-1.5">
						<span class="text-muted-foreground tabular-nums">{formatTimestamp(s.at)}</span>
						<span class="min-w-0 flex-1 basis-40 break-words">
							{@render result(s)}
							{#if s.manual}<span class="text-muted-foreground">· manual</span>{/if}
						</span>
					</li>
				{/each}
			</ul>
		{/if}
	{/if}
</div>
