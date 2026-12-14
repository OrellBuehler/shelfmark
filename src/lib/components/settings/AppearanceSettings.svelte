<script lang="ts">
	import Monitor from "@lucide/svelte/icons/monitor";
	import Moon from "@lucide/svelte/icons/moon";
	import Palette from "@lucide/svelte/icons/palette";
	import Sun from "@lucide/svelte/icons/sun";
	import { setMode, userPrefersMode } from "mode-watcher";
	import { cn } from "#lib/utils";

	const modes = [
		{ value: "light", label: "Light", icon: Sun },
		{ value: "dark", label: "Dark", icon: Moon },
		{ value: "system", label: "Same as the device", icon: Monitor }
	] as const;
</script>

<div class="space-y-4">
	<div class="flex items-center gap-2">
		<Palette class="size-4 text-brand" />
		<h2 class="text-sm font-semibold">Appearance</h2>
	</div>
	<div class="grid gap-3 sm:grid-cols-3" role="radiogroup" aria-label="Theme">
		{#each modes as m (m.value)}
			{@const on = userPrefersMode.current === m.value}
			<button
				type="button"
				role="radio"
				aria-checked={on}
				class={cn(
					"flex items-center gap-2.5 rounded-lg border bg-card p-3.5 text-left text-sm font-medium outline-none hover:bg-accent/50 focus-visible:ring-2 focus-visible:ring-ring",
					on && "border-brand"
				)}
				onclick={() => setMode(m.value)}
			>
				<m.icon class="size-4 text-muted-foreground" />
				{m.label}
			</button>
		{/each}
	</div>
	<p class="text-xs text-muted-foreground">The theme is kept in this browser.</p>
</div>
