<script lang="ts">
	import { onMount } from "svelte";
	import { Button } from "#lib/components/ui/button";
	import * as Dialog from "#lib/components/ui/dialog";
	import { errorMessage, formatTimestamp } from "#lib/format";
	import type { KindleDevice } from "#lib/kindle";
	import { look, type DeviceLook, type Shelf } from "#lib/look";
	import { profiles, type Profiles } from "#lib/profiles";
	import { cn } from "#lib/utils";
	import { approximatedFont } from "./preview/model";
	import ScreenPreview, { collectionsMade, HELD_BACK, heldBack, superseded, type View } from "./ScreenPreview.svelte";
	import Segments from "./Segments.svelte";

	let { device, onclose }: { device: KindleDevice; onclose: () => void } = $props();

	type Source = "device" | "live";

	const LABELS: Record<View, string> = { sleep: "Sleep screen", browser: "File browser", page: "Book page", collections: "Collections" };

	let data = $state.raw<DeviceLook | null>(null);
	let sets = $state.raw<Profiles | null>(null);
	let shelf = $state.raw<Shelf | null>(null);
	let loadError = $state("");
	let view = $state<View>("sleep");
	let chosen = $state<Source | null>(null);
	let drawn = $state<string[]>([]);
	let broken = $state("");

	const link = $derived(sets?.devices.find((d) => d.id === device.id));
	const profile = $derived(sets?.profiles.find((p) => p.id === link?.profile));
	const held = $derived(!!profile && heldBack(profile, link?.applied));
	const waiting = $derived(!!profile && link?.applied !== profile.updated && !held);
	const settings = $derived(profile?.settings ?? {});
	const source = $derived.by<Source>(() => {
		if (chosen) return chosen;
		const stale = view === "sleep" && superseded(settings, data, sets?.wallpapers ?? []);
		return data?.screens.sleep && !waiting && !stale ? "device" : "live";
	});
	const views = $derived<View[]>(["sleep", "browser", "page", ...(collectionsMade(settings, data, shelf) ? (["collections"] as const) : [])]);
	const shot = $derived.by(() => {
		const found = view === "collections" ? undefined : data?.screens[view];
		return found && found.sha256 !== broken ? found : null;
	});
	const sources = $derived([
		{ value: "device", label: "On the device" },
		{ value: "live", label: profile ? "With these settings" : "Preview" }
	]);
	const font = $derived(settings.reading?.font ?? data?.look?.settings?.reading?.font);
	const substitute = $derived(source === "live" && view === "page" ? approximatedFont(font) : null);
	const earlier = $derived(!!shot && !!data?.at && shot.at < data.at);

	onMount(() => void load());

	async function load() {
		loadError = "";
		try {
			const [found, listed] = await Promise.all([look.get(device.id), profiles.list()]);
			data = found;
			sets = listed;
		} catch (e) {
			loadError = errorMessage(e);
			return;
		}
		try {
			shelf = await look.shelf(device.id);
		} catch {
			shelf = null;
		}
	}

	function missing() {
		if (view === "collections") return "KOReader's collections are not pictured.";
		if (!data?.look) return "Shown after the device's next sync.";
		if (view === "page") {
			return data.look.book
				? "No picture of a book page yet. It is taken when the device syncs with a book open."
				: "KOReader showed no book at the last sync.";
		}
		if (view === "browser") return "No picture of the file browser yet. It is taken when the device syncs from the file browser.";
		return "Shown after the device's next sync.";
	}
</script>

<Dialog.Root open onOpenChange={(o) => !o && onclose()}>
	<Dialog.Content class="flex max-h-[min(94dvh,920px)] max-w-[calc(100%-1rem)] flex-col gap-0 overflow-hidden p-0 sm:max-w-xl [@media(max-height:34rem)]:block [@media(max-height:34rem)]:overflow-y-auto">
		<header class="space-y-1 border-b py-3 pr-14 pl-4">
			<Dialog.Title class="truncate text-base font-semibold">Screen of {device.name}</Dialog.Title>
			<Dialog.Description class="text-xs text-muted-foreground">
				{#if data?.at}
					As reported {formatTimestamp(data.at)}.
				{:else if data}
					Not reported yet.
				{:else}
					The device's screen.
				{/if}
			</Dialog.Description>
		</header>

		{#if loadError}
			<div class="space-y-2 p-4">
				<p class="text-[13px] text-destructive" role="alert">{loadError}</p>
				<Button size="sm" variant="outline" onclick={load}>Try again</Button>
			</div>
		{:else if !data || !sets}
			<div class="flex justify-center p-4">
				<div class="aspect-[2/3] w-full max-w-64 animate-pulse rounded-lg bg-muted"></div>
			</div>
		{:else}
			<div class="flex flex-wrap items-center justify-between gap-2 border-b px-4 py-2">
				<Segments
					label="Screen"
					class={cn(views.length > 3 && "max-sm:grid max-sm:w-full max-sm:grid-cols-2")}
					value={view}
					options={views.map((v) => ({ value: v, label: LABELS[v] }))}
					onchange={(v) => (view = v as View)}
				/>
				<Segments label="Picture" value={source} options={sources} onchange={(v) => (chosen = v as Source)} />
			</div>

			<div class="thin-scroll min-h-0 flex-1 overflow-y-auto p-4 [@media(max-height:34rem)]:overflow-visible">
				<div class="mx-auto w-full max-w-[max(13rem,min(100%,calc((min(94dvh,920px)-17rem)*0.68)))]">
					{#if source === "live"}
						<ScreenPreview {view} device={device.id} facts={data} {shelf} {settings} wallpapers={sets.wallpapers} bind:notes={drawn} />
					{:else if shot}
						<ScreenPreview {view} device={device.id} facts={data} {shelf} {settings} wallpapers={sets.wallpapers} picture={shot} onbroken={() => (broken = shot.sha256)} />
					{:else}
						<div class="flex aspect-[3/4] flex-col items-center justify-center gap-3 rounded-lg border border-dashed p-4 text-center">
							<p class="text-[13px] text-muted-foreground">{missing()}</p>
							{#if !data.look}
								<p class="text-xs text-muted-foreground">If it stays empty, check “Show this device's screen in Shelfmark” in the plugin menu.</p>
							{/if}
							<Button size="sm" variant="outline" onclick={() => (chosen = "live")}>Show {profile ? "with these settings" : "a preview"}</Button>
						</div>
					{/if}
				</div>
			</div>

			<div class={cn("space-y-0.5 border-t px-4 py-3 text-xs text-muted-foreground [overflow-wrap:anywhere]", source === "device" && !shot && !waiting && !held && "sr-only")} aria-live="polite">
				{#if source === "device"}
					{#if shot}
						<p>{earlier ? "From an earlier sync," : "Pictured"} {formatTimestamp(shot.at)}.</p>
					{/if}
					{#if waiting && profile}<p>“{profile.name}” is applied at the next sync.</p>{/if}
				{:else}
					<p>
						{#if profile}
							Drawn here from “{profile.name}”.
							{waiting ? "Applied at the next sync." : "The device has applied it."}
						{:else if data.look}
							Drawn here from what the device reported. It can differ from the device in detail.
						{/if}
					</p>
					{#each drawn as note (note)}
						<p>{note}</p>
					{/each}
					{#if !data.look}<p>{device.name} has not reported yet: this is a generic 1236 × 1648 reader with KOReader's defaults{shelf?.files.length ? "" : " and sample books"}.</p>{/if}
					{#if substitute}<p>{font} is drawn with {substitute} here.</p>{/if}
				{/if}
				{#if held}<p>{HELD_BACK}</p>{/if}
			</div>
		{/if}
	</Dialog.Content>
</Dialog.Root>
