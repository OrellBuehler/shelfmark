<script lang="ts">
	import Activity from "@lucide/svelte/icons/activity";
	import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
	import { formatTimestamp } from "#lib/format";
	import type { DeviceSync } from "#lib/kindle";
	import { cn } from "#lib/utils";
	import { outcome, type Tab } from "./DeviceActivity.svelte";

	let { last, crash, onopen }: { last: DeviceSync; crash?: number | null; onopen: (tab: Tab) => void } = $props();

	const RECENT = 7 * 24 * 60 * 60 * 1000;

	const recent = $derived(crash != null && Date.now() - crash < RECENT ? crash : null);
</script>

<div class="border-t pt-2 text-[13px]">
	<button
		type="button"
		class="flex w-full items-start gap-1.5 rounded py-1 text-left outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
		aria-haspopup="dialog"
		onclick={() => onopen("syncs")}
	>
		<Activity class="mt-0.5 size-4 shrink-0" />
		<span class="line-clamp-3 min-w-0 flex-1 break-words">
			<span class="font-medium">Syncs and logs</span>
			<span class="text-muted-foreground">{formatTimestamp(last.at)} ·</span>
			<span class={cn((!last.ok || last.failed > 0) && "text-destructive")}>{outcome(last)}</span>
		</span>
	</button>
	{#if recent !== null}
		<button
			type="button"
			class="flex w-full items-start gap-1.5 rounded py-1 text-left text-destructive outline-none focus-visible:ring-2 focus-visible:ring-ring"
			aria-haspopup="dialog"
			onclick={() => onopen("crashes")}
		>
			<TriangleAlert class="mt-0.5 size-4 shrink-0" />
			<span class="min-w-0 flex-1">KOReader stopped unexpectedly {formatTimestamp(recent)}</span>
		</button>
	{/if}
</div>
