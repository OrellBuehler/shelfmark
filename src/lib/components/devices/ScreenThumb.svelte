<script lang="ts">
	import { formatTimestamp } from "#lib/format";
	import { look, type DeviceLook } from "#lib/look";
	import type { ReaderSettings, Wallpaper } from "#lib/profiles";
	import { cn } from "#lib/utils";
	import DeviceFrame from "./preview/DeviceFrame.svelte";
	import DeviceScreen from "./preview/DeviceScreen.svelte";
	import { superseded } from "./ScreenPreview.svelte";

	let {
		device,
		name,
		data,
		settings,
		wallpapers,
		onopen,
		class: className
	}: {
		device: number;
		name: string;
		data: DeviceLook | null | undefined;
		settings: ReaderSettings;
		wallpapers: Wallpaper[];
		onopen: () => void;
		class?: string;
	} = $props();

	let broken = $state("");

	const shot = $derived.by(() => {
		const found = data?.screens.sleep;
		return found && found.sha256 !== broken && !superseded(settings, data ?? null, wallpapers) ? found : null;
	});
</script>

<button
	type="button"
	class={cn("group flex flex-col items-center gap-1 rounded-md outline-none focus-visible:ring-2 focus-visible:ring-ring", className)}
	aria-haspopup="dialog"
	aria-label="Screen of {name}"
	title={shot ? `Sleep screen, ${data?.at && shot.at < data.at ? "from an earlier sync" : "pictured"} ${formatTimestamp(shot.at)}` : "Preview of the sleep screen"}
	onclick={onopen}
>
	<div class="w-full" inert>
		{#if data === undefined}
			<div class="aspect-[2/3] w-full animate-pulse rounded-md bg-muted"></div>
		{:else}
			<DeviceFrame facts={data}>
				{#if shot}
					<img
						src={look.screen(device, "sleep", shot)}
						alt=""
						loading="lazy"
						decoding="async"
						class="block w-full"
						style="aspect-ratio:{shot.width}/{shot.height}"
						onerror={() => (broken = shot.sha256)}
					/>
				{:else}
					<DeviceScreen view="sleep" {device} facts={data} shelf={null} {settings} {wallpapers} />
				{/if}
			</DeviceFrame>
		{/if}
	</div>
	<span class="text-[11px] text-muted-foreground group-hover:text-foreground">{shot ? "Sleep screen" : "Preview"}</span>
</button>
