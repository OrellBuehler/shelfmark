<script lang="ts" module>
	import type { DeviceLook, Shelf } from "#lib/look";
	import type { Profile, ReaderSettings, Wallpaper } from "#lib/profiles";
	import { collections, effective } from "./preview/model";

	export type View = "sleep" | "browser" | "page" | "collections";

	export const HELD_BACK = "Sorted by name until the plugin is updated and KOReader restarted.";

	export function heldBack(profile: Profile, applied: number | null | undefined) {
		return applied === profile.updated - 1 && ["title", "authors", "series"].includes(profile.settings.library?.sort ?? "");
	}

	export function superseded(settings: ReaderSettings, facts: DeviceLook | null, wallpapers: Wallpaper[]) {
		const shot = facts?.screens.sleep;
		if (!shot || !facts?.at || shot.at >= facts.at) return false;
		const { show, wallpaper } = effective(facts.look, settings).sleep;
		if (show === "cover") return facts.look?.book?.id != null;
		if (show === "wallpaper") return wallpapers.some((w) => w.id === wallpaper);
		if (show === "wallpapers") return wallpapers.length > 0;
		return show === "keep";
	}

	export function collectionsMade(settings: ReaderSettings, facts: DeviceLook | null, shelf: Shelf | null) {
		const eff = effective(facts?.look, settings);
		return eff.files.collections !== "none" && (!shelf || collections(shelf, eff).length > 1);
	}

	export function frontLight(settings: ReaderSettings, facts: DeviceLook | null) {
		const now = facts?.look?.settings?.device;
		return { light: settings.device?.light ?? now?.light ?? null, warmth: settings.device?.warmth ?? now?.warmth ?? null };
	}
</script>

<script lang="ts">
	import { look, type Screenshot } from "#lib/look";
	import DeviceFrame from "./preview/DeviceFrame.svelte";
	import DeviceScreen from "./preview/DeviceScreen.svelte";

	let {
		view,
		device,
		facts,
		shelf,
		settings,
		wallpapers,
		picture,
		onbroken,
		notes = $bindable([])
	}: {
		view: View;
		device: number | null;
		facts: DeviceLook | null;
		shelf: Shelf | null;
		settings: ReaderSettings;
		wallpapers: Wallpaper[];
		picture?: Screenshot;
		onbroken?: () => void;
		notes?: string[];
	} = $props();

	const lit = $derived(frontLight(settings, facts));
</script>

<DeviceFrame {facts} light={picture ? null : lit.light} warmth={picture ? null : lit.warmth}>
	{#if picture && device !== null && view !== "collections"}
		<img
			src={look.screen(device, view, picture)}
			alt="Captured from the device"
			class="block w-full"
			style="aspect-ratio:{picture.width}/{picture.height}"
			onerror={onbroken}
		/>
	{:else}
		<DeviceScreen {view} {device} {facts} {shelf} {settings} {wallpapers} bind:notes />
	{/if}
</DeviceFrame>
