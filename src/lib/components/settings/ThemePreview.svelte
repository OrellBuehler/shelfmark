<script lang="ts">
	import type { ThemeId } from "#lib/appearance.svelte";

	let { theme, dark = false, class: className }: { theme: ThemeId; dark?: boolean; class?: string } = $props();
</script>

<span data-theme={theme} class={["flex h-24 min-w-0 flex-1 gap-1.5 bg-sidebar p-2", dark && "dark", className]} aria-hidden="true">
	<span class="flex w-1/4 flex-col gap-1.5 pt-1">
		<span class="h-2 rounded-full bg-soft"></span>
		<span class="h-1 w-4/5 rounded-full bg-muted-foreground/50"></span>
		<span class="h-1 w-3/5 rounded-full bg-muted-foreground/50"></span>
	</span>
	<span class="flex min-w-0 flex-1 flex-col gap-1.5 rounded-md border border-border bg-background p-1.5">
		<span class="h-1.5 w-1/2 rounded-full bg-foreground"></span>
		<span class="grid flex-1 grid-cols-4 gap-1">
			<span class="rounded-sm bg-primary"></span>
			<span class="rounded-sm bg-border"></span>
			<span class="rounded-sm bg-ribbon"></span>
			<span class="rounded-sm bg-soft"></span>
		</span>
		<span class="h-1 rounded-full bg-border"><span class="block h-1 w-3/5 rounded-full bg-ribbon"></span></span>
	</span>
</span>
