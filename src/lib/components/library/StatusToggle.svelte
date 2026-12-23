<script lang="ts">
	import type { BookSummary } from "#lib/api";
	import { Button } from "#lib/components/ui/button";
	import { STATUS_OPTIONS, lib } from "#lib/stores/library.svelte";
	import { cn } from "#lib/utils";

	let { book }: { book: BookSummary } = $props();
</script>

<div class="flex rounded-md bg-muted/70 p-0.5" role="group" aria-label="Reading status">
	{#each STATUS_OPTIONS as o (o.value)}
		{@const on = book.status === o.value}
		<Button
			variant={on ? "secondary" : "ghost"}
			size="xs"
			class={cn("flex-1 phone:h-9 phone:text-[13px]", on && "bg-background shadow-xs hover:bg-background")}
			aria-pressed={on}
			onclick={() => lib.setBookStatus(book.id, { status: on ? null : o.value })}
		>
			{o.label}
		</Button>
	{/each}
</div>
