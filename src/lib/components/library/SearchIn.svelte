<script lang="ts">
	import { lib } from "#lib/stores/library.svelte";
	import { cn } from "#lib/utils";

	const options = [
		{ inside: false, label: "Titles and details" },
		{ inside: true, label: "Inside the books" }
	];
</script>

{#if lib.text.trim() && lib.scope !== "audiobooks"}
	<div class="flex shrink-0 gap-1.5 px-5 pb-2 phone:border-b phone:px-3 phone:py-2" role="group" aria-label="Search in">
		{#each options as option (option.label)}
			{@const on = lib.inside === option.inside}
			<button
				type="button"
				class={cn(
					"h-7 rounded-full px-3 text-xs font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring phone:h-8",
					on ? "bg-soft text-soft-foreground" : "bg-secondary text-muted-foreground hover:text-foreground"
				)}
				aria-pressed={on}
				onclick={() => lib.setInside(option.inside)}
			>
				{option.label}
			</button>
		{/each}
	</div>
{/if}
