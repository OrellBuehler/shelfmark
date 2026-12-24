<script lang="ts">
	import Check from "@lucide/svelte/icons/check";
	import Monitor from "@lucide/svelte/icons/monitor";
	import Moon from "@lucide/svelte/icons/moon";
	import Palette from "@lucide/svelte/icons/palette";
	import Sun from "@lucide/svelte/icons/sun";
	import { appearance, themes } from "#lib/appearance.svelte";
	import { Switch } from "#lib/components/ui/switch";
	import { cn } from "#lib/utils";
	import ThemePreview from "./ThemePreview.svelte";

	const modes = [
		{ value: "light", label: "Light", icon: Sun },
		{ value: "dark", label: "Dark", icon: Moon },
		{ value: "system", label: "Same as the device", icon: Monitor }
	] as const;
</script>

<div class="space-y-8">
	<section class="space-y-4">
		<div class="flex items-center gap-2">
			<Palette class="size-4 text-primary" />
			<h2 class="text-sm font-semibold">Theme</h2>
		</div>
		<div class="grid grid-cols-2 gap-3 xl:grid-cols-3" role="radiogroup" aria-label="Theme">
			{#each themes as t (t.id)}
				{@const on = appearance.theme === t.id}
				<button
					type="button"
					role="radio"
					aria-checked={on}
					class={cn(
						"overflow-hidden rounded-xl border bg-card text-left outline-none focus-visible:ring-2 focus-visible:ring-ring",
						on ? "border-primary ring-1 ring-primary" : "hover:border-primary/50"
					)}
					onclick={() => appearance.setTheme(t.id)}
				>
					<span class="flex"><ThemePreview theme={t.id} class="phone:dark:hidden" /><ThemePreview theme={t.id} dark class="phone:not-dark:hidden" /></span>
					<span class="flex items-center gap-2 px-3.5 py-3">
						<span class="min-w-0 flex-1">
							<span class="block text-sm font-semibold">{t.name}</span>
							<span class="block text-xs text-muted-foreground">{t.hint}</span>
						</span>
						{#if on}
							<span class="flex size-5 shrink-0 items-center justify-center rounded-full bg-primary text-primary-foreground"><Check class="size-3.5" /></span>
						{/if}
					</span>
				</button>
			{/each}
		</div>
	</section>

	<section class="space-y-4">
		<h2 class="text-sm font-semibold">Light or dark</h2>
		<div class="grid gap-3 sm:grid-cols-3" role="radiogroup" aria-label="Light or dark">
			{#each modes as m (m.value)}
				{@const on = appearance.mode === m.value}
				<button
					type="button"
					role="radio"
					aria-checked={on}
					class={cn(
						"flex items-center justify-center gap-2.5 rounded-xl border p-3 text-sm font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring",
						on ? "border-primary bg-soft text-soft-foreground" : "bg-card hover:border-primary/50"
					)}
					onclick={() => appearance.setMode(m.value)}
				>
					<m.icon class="size-4" />{m.label}
				</button>
			{/each}
		</div>
	</section>

	<section class="divide-y border-y">
		{#if appearance.canShare}
			<label class="flex items-center gap-6 py-4">
				<span class="min-w-0 flex-1">
					<span class="block text-sm font-medium">Use this theme on all my devices</span>
					<span class="block text-[13px] text-muted-foreground">Saved with your account. Turn it off to choose one for this browser only.</span>
				</span>
				<Switch checked={appearance.shared} onCheckedChange={(v) => appearance.setShared(v)} aria-label="Use this theme on all my devices" />
			</label>
		{/if}
		<label class="flex items-center gap-6 py-4">
			<span class="min-w-0 flex-1">
				<span class="block text-sm font-medium">Color book pages like the theme</span>
				<span class="block text-[13px] text-muted-foreground">The reader's Auto setting uses the theme's page color instead of its own.</span>
			</span>
			<Switch checked={appearance.pages} onCheckedChange={(v) => appearance.setPages(v)} aria-label="Color book pages like the theme" />
		</label>
	</section>
</div>
