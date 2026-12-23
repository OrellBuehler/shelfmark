<script lang="ts">
	import X from "@lucide/svelte/icons/x";
	import type { Snippet } from "svelte";
	import { Button } from "#lib/components/ui/button";
	import * as Sheet from "#lib/components/ui/sheet";
	import { cn } from "#lib/utils";

	let {
		open,
		title,
		onclose,
		class: className,
		children
	}: { open: boolean; title: string; onclose: () => void; class?: string; children: Snippet } = $props();

	const CLOSE_AT = 80;

	let from = 0;
	let dragged = $state(0);
	let panel = $state<HTMLElement | null>(null);

	function onpointerdown(e: PointerEvent) {
		if ((e.target as HTMLElement).closest("button")) return;
		from = e.clientY;
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
	}

	function onpointermove(e: PointerEvent) {
		if ((e.currentTarget as HTMLElement).hasPointerCapture(e.pointerId)) dragged = Math.max(0, e.clientY - from);
	}

	function release(e: PointerEvent) {
		if (e.type === "pointerup" && dragged > CLOSE_AT) onclose();
		dragged = 0;
	}
</script>

<Sheet.Root {open} onOpenChange={(o) => !o && onclose()}>
	<Sheet.Content
		bind:ref={panel}
		side="bottom"
		showCloseButton={false}
		aria-describedby={undefined}
		class={cn("gap-0 overflow-hidden rounded-t-2xl p-0", className)}
		style="translate:0 {dragged}px"
		onOpenAutoFocus={(e) => {
			e.preventDefault();
			panel?.focus();
		}}
	>
		<div
			class="relative flex h-12 shrink-0 touch-none items-center border-b pr-2 pl-4"
			role="presentation"
			{onpointerdown}
			{onpointermove}
			onpointerup={release}
			onpointercancel={release}
		>
			<span class="absolute top-1.5 left-1/2 h-1 w-9 -translate-x-1/2 rounded-full bg-foreground/20"></span>
			<Sheet.Title class="min-w-0 flex-1 truncate pt-1 text-sm font-semibold">{title}</Sheet.Title>
			<Button variant="ghost" size="icon" aria-label="Close" onclick={onclose}><X /></Button>
		</div>
		<div class="flex min-h-0 flex-1 flex-col">{@render children()}</div>
	</Sheet.Content>
</Sheet.Root>
