<script lang="ts">
	import RotateCw from "@lucide/svelte/icons/rotate-cw";
	import Trash from "@lucide/svelte/icons/trash";
	import X from "@lucide/svelte/icons/x";
	import { Button } from "#lib/components/ui/button";
	import { formatDateTime } from "#lib/format";
	import { kindle, type KindleQueued } from "#lib/kindle";

	let { rows, busy, run }: { rows: KindleQueued[]; busy: boolean; run: (work: () => Promise<unknown>) => unknown } = $props();
</script>

<ul class="divide-y">
	{#each rows as q (`${q.target}|${q.bookId}`)}
		<li class="flex flex-wrap items-center gap-x-3 gap-y-1 py-2 text-[13px]">
			<div class="min-w-0 flex-1">
				<p class="truncate font-medium">{q.title}</p>
				<p class="truncate text-xs text-muted-foreground">
					{#if q.error}<span class="text-destructive">{q.error}</span>
					{:else if q.removing}Will be removed from the device at its next sync
					{:else if q.onDevice}On the device since {formatDateTime(q.delivered ?? q.queued)}
					{:else if q.delivered}Delivered {formatDateTime(q.delivered)}
					{:else}Waiting since {formatDateTime(q.queued)}{/if}
				</p>
			</div>
			{#if q.error || q.delivered}
				<Button size="icon-xs" variant="ghost" aria-label="Send {q.title} again" title="Send again" disabled={busy} onclick={() => run(() => kindle.send([q.bookId], q.target))}>
					<RotateCw />
				</Button>
			{/if}
			{#if q.onDevice}
				{#if !q.removing}
					<Button size="icon-xs" variant="ghost" aria-label="Remove {q.title} from the device" title="Remove from the device" disabled={busy} onclick={() => run(() => kindle.removeFromDevice(q.target, q.bookId))}>
						<Trash />
					</Button>
				{/if}
			{:else}
				<Button size="icon-xs" variant="ghost" aria-label="Remove {q.title} from the list" title="Remove from the list" disabled={busy} onclick={() => run(() => kindle.remove(q.target, q.bookId))}>
					<X />
				</Button>
			{/if}
		</li>
	{/each}
</ul>
