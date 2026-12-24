<script lang="ts">
	import Monitor from "@lucide/svelte/icons/monitor";
	import Moon from "@lucide/svelte/icons/moon";
	import Sun from "@lucide/svelte/icons/sun";
	import { mode } from "mode-watcher";
	import { appearance, themes } from "#lib/appearance.svelte";
	import { cn } from "#lib/utils";

	const modes = [
		{ value: "light", label: "Light", icon: Sun },
		{ value: "dark", label: "Dark", icon: Moon },
		{ value: "system", label: "Auto", icon: Monitor }
	] as const;
</script>

<div class="grid grid-cols-3 gap-2" role="radiogroup" aria-label="Theme">
	{#each themes as t (t.id)}
		{@const on = appearance.theme === t.id}
		<button
			type="button"
			role="radio"
			aria-checked={on}
			class={cn("flex flex-col items-center gap-1.5 rounded-lg text-xs outline-none focus-visible:ring-2 focus-visible:ring-ring", on ? "font-semibold" : "text-muted-foreground hover:text-foreground")}
			onclick={() => appearance.setTheme(t.id)}
		>
			<span class={cn("block w-full rounded-lg p-0.5", on ? "bg-primary" : "bg-border")}>
				<span data-theme={t.id} class={cn("flex h-9 items-center justify-center gap-1.5 rounded-md bg-sidebar", mode.current === "dark" && "dark")}>
					<span class="size-4 rounded-full bg-primary"></span>
					<span class="h-4 w-2 rounded-full bg-ribbon"></span>
				</span>
			</span>
			{t.name}
		</button>
	{/each}
</div>
<div class="flex rounded-md bg-muted p-0.5" role="radiogroup" aria-label="Light or dark">
	{#each modes as m (m.value)}
		{@const on = appearance.mode === m.value}
		<button
			type="button"
			role="radio"
			aria-checked={on}
			class={cn("flex h-7 flex-1 items-center justify-center gap-1.5 rounded text-xs font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring", on ? "bg-background shadow-xs" : "text-muted-foreground hover:text-foreground")}
			onclick={() => appearance.setMode(m.value)}
		>
			<m.icon class="size-3.5" />{m.label}
		</button>
	{/each}
</div>
