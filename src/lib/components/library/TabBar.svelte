<script lang="ts">
	import Settings from "@lucide/svelte/icons/settings";
	import { lib } from "#lib/stores/library.svelte";
	import { cn } from "#lib/utils";
	import { pages } from "./pages";

	const tabs = $derived([...pages(), { value: "settings" as const, label: "Settings", icon: Settings }]);
</script>

<nav class="flex h-15 shrink-0 items-stretch border-t bg-background px-1 [@media(max-height:32rem)]:h-11" aria-label="Pages">
	{#each tabs as t (t.value)}
		{@const on = lib.page === t.value}
		<button
			type="button"
			aria-current={on ? "page" : undefined}
			class={cn(
				"flex min-w-0 flex-1 flex-col items-center justify-center gap-0.5 rounded-md text-[11px] font-semibold outline-none focus-visible:ring-2 focus-visible:ring-ring [@media(max-height:32rem)]:flex-row [@media(max-height:32rem)]:gap-1.5",
				on ? "text-soft-foreground" : "text-muted-foreground"
			)}
			onclick={() => (lib.page = t.value)}
		>
			<span class={cn("rounded-full px-4 py-1", on && "bg-soft")}><t.icon class="size-5 shrink-0" /></span>
			<span class="max-w-full truncate">{t.label}</span>
		</button>
	{/each}
</nav>
