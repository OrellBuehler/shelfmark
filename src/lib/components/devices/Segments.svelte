<script lang="ts">
	import { cn } from "#lib/utils";

	let {
		options,
		value,
		label,
		onchange,
		class: className
	}: {
		options: { value: string; label: string }[];
		value: string;
		label: string;
		onchange: (value: string) => void;
		class?: string;
	} = $props();
</script>

<div class={cn("flex w-fit max-w-full flex-wrap rounded-md bg-muted p-0.5", className)} role="group" aria-label={label}>
	{#each options as o (o.value)}
		<button
			type="button"
			class={cn(
				"rounded px-2.5 py-1 text-xs outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring",
				value === o.value ? "bg-background font-medium shadow-sm" : "text-muted-foreground hover:text-foreground"
			)}
			aria-pressed={value === o.value}
			onclick={() => onchange(o.value)}
		>
			{o.label}
		</button>
	{/each}
</div>
