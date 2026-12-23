<script lang="ts">
	import type { Snippet } from "svelte";
	import type { DeviceLook } from "#lib/look";
	import { cn } from "#lib/utils";

	let {
		facts,
		light = null,
		warmth = null,
		children,
		class: className
	}: {
		facts: DeviceLook | null;
		light?: number | null;
		warmth?: number | null;
		children: Snippet;
		class?: string;
	} = $props();

	const clamp = (v: number) => Math.min(100, Math.max(0, v));
	const screen = $derived(facts?.look?.screen);
	const dim = $derived(light === null || screen?.light === false ? 0 : (1 - clamp(light) / 100) * 0.16);
	const warm = $derived(warmth === null || screen?.warmth === false || light === 0 ? 0 : (clamp(warmth) / 100) * 0.3);
</script>

<div class={cn("w-full rounded-[6%/4.5%] bg-neutral-300 px-[4.5%] pt-[4.5%] pb-[10%] shadow-md ring-1 ring-black/10 ring-inset dark:bg-neutral-700 dark:ring-white/10", className)}>
	<div class="relative overflow-hidden rounded-[2px] bg-white ring-1 ring-black/25 dark:ring-black/60">
		{@render children()}
		{#if dim}
			<div class="pointer-events-none absolute inset-0 bg-black" style="opacity:{dim}"></div>
		{/if}
		{#if warm}
			<div class="pointer-events-none absolute inset-0 bg-[#ff9d2e] mix-blend-multiply" style="opacity:{warm}"></div>
		{/if}
	</div>
</div>
