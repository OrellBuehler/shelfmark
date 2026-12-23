<script lang="ts" module>
	const WIDTHS = [120, 240, 400, 600, 800, 1200];
</script>

<script lang="ts">
	import { look, type DeviceLook, type Shelf } from "#lib/look";
	import { profiles } from "#lib/profiles";
	import BrowserScreen from "./BrowserScreen.svelte";
	import { coverOf } from "./Cover.svelte";
	import Glyph from "./Glyph.svelte";
	import type { Effective, Screen, sleepParts } from "./model";
	import PageScreen from "./PageScreen.svelte";

	let {
		screen,
		eff,
		device,
		facts,
		shelf,
		parts,
		shown,
		missing = $bindable(false)
	}: {
		screen: Screen;
		eff: Effective;
		device: number | null;
		facts: DeviceLook | null;
		shelf: Shelf | null;
		parts: ReturnType<typeof sleepParts>;
		shown: number;
		missing?: boolean;
	} = $props();

	const p = (v: number) => Math.round((v * screen.scale) / 2.06);
	const wanted = $derived(WIDTHS.find((width) => width >= shown * window.devicePixelRatio) ?? 1200);

	function captured(kind: keyof DeviceLook["screens"]) {
		const shot = facts?.screens[kind];
		return shot && device !== null ? look.screen(device, kind, shot) : null;
	}

	const source = $derived.by(() => {
		const picture = parts.picture;
		if (!picture) return null;
		if (picture.kind === "cover") return coverOf(picture.id, picture.title, picture.author, wanted);
		if (picture.kind === "wallpaper") return profiles.picture(picture.id);
		return captured(picture.screen);
	});
	const whole = $derived(parts.picture?.kind === "capture");
	const darkened = $derived(eff.reading.night && !parts.picture);
	const dark = $derived(facts?.look?.settings?.reading?.night ?? false);
	const under = $derived(parts.under?.capture && dark === darkened ? captured(parts.under.capture) : null);
	const beneath = $derived({ ...eff, reading: { ...eff.reading, night: darkened } });

	let natural = $state({ source: "", ratio: 0 });
	let broken = $state("");

	const failed = $derived(!!source && broken === source);
	$effect(() => {
		missing = failed;
	});
	const stretched = $derived.by(() => {
		if (!parts.stretch) return false;
		if (parts.limit === null || natural.source !== source || !natural.ratio) return true;
		return Math.abs(100 - (natural.ratio / (screen.width / screen.height)) * 100) <= parts.limit;
	});

	const text = $derived(Math.floor((screen.width * 2) / 3));
	const wide = $derived(text + p(8) + p(22) + p(83) + p(21));
	let tall = $state(0);
</script>

<div class="absolute inset-0" style="background:{parts.background === 'black' ? '#000' : '#fff'}"></div>

{#if parts.under}
	<div class="absolute inset-0 bg-white" style={darkened && !under ? "filter:invert(1)" : ""}>
		{#if under}
			<img src={under} alt="" class="size-full" />
		{:else if parts.under.live === "page"}
			<PageScreen {screen} eff={beneath} {facts} />
		{:else}
			<BrowserScreen {screen} eff={beneath} {facts} {shelf} />
		{/if}
	</div>
{/if}

{#if source && !failed}
	<img
		src={source}
		alt=""
		class="absolute inset-0 size-full max-w-none"
		style="object-fit:{whole || stretched ? 'fill' : 'contain'};{whole && dark !== eff.reading.night ? 'filter:invert(1)' : ''}"
		onload={(e) => (natural = { source: source!, ratio: (e.currentTarget as HTMLImageElement).naturalWidth / (e.currentTarget as HTMLImageElement).naturalHeight })}
		onerror={() => (broken = source!)}
	/>
{:else if (parts.note || failed) && !parts.under}
	<div class="absolute inset-0 flex items-center justify-center">
		<Glyph name="picture" width={p(240)} color="#bbb" />
	</div>
{/if}

{#if parts.message}
	{@const message = parts.message}
	{@const banner = message.container === "banner"}
	<div
		class={["absolute flex items-center bg-white text-black", !banner && "border-black"]}
		bind:offsetHeight={tall}
		style="left:{banner ? 0 : Math.floor((screen.width - wide) / 2)}px;width:{banner ? screen.width : wide}px;top:{Math.floor((screen.height - tall) * (1 - message.position / 100))}px;opacity:{message.alpha / 100};font-size:{p(50)}px;line-height:{p(65)}px;{banner ? '' : `border-width:${p(4)}px;border-radius:${p(15)}px;padding:${p(11)}px;gap:${p(21)}px;`}{eff.reading.night ? 'filter:invert(1)' : ''}"
	>
		{#if !banner}<Glyph name="info" width={p(83)} class="shrink-0" />{/if}
		<div class={["wrap-anywhere whitespace-pre-wrap", banner && "w-full text-center"]} style="padding:{p(2)}px 0;{banner ? '' : `width:${text}px`}">{message.text}</div>
	</div>
{/if}
