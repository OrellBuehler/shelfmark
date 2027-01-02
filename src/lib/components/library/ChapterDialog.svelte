<script lang="ts">
	import { untrack } from "svelte";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import MapPin from "@lucide/svelte/icons/map-pin";
	import Pause from "@lucide/svelte/icons/pause";
	import Play from "@lucide/svelte/icons/play";
	import Plus from "@lucide/svelte/icons/plus";
	import Trash from "@lucide/svelte/icons/trash-2";
	import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
	import { api, type AudiobookInfo } from "#lib/api";
	import { Button } from "#lib/components/ui/button";
	import * as Dialog from "#lib/components/ui/dialog";
	import { Input } from "#lib/components/ui/input";
	import { formatClock, plural } from "#lib/format";
	import { imports } from "#lib/stores/imports.svelte";
	import { lib } from "#lib/stores/library.svelte";
	import { player } from "#lib/stores/player.svelte";
	import { cn } from "#lib/utils";

	interface Row {
		key: number;
		title: string;
		ms: number;
		time: string;
		unsure: boolean;
	}

	let info = $state.raw<AudiobookInfo | null>(null);
	let rows = $state<Row[]>([]);
	let saving = $state(false);
	let next = 0;

	const id = $derived(imports.editing);
	const loaded = $derived(id !== null && player.audiobookId === id);
	const unsure = $derived(rows.filter((r) => r.unsure).length);
	const playing = $derived.by(() => {
		if (!loaded) return null;
		const before = rows.filter((r) => r.ms <= player.position + 1);
		return before.reduce<Row | null>((last, r) => (last && last.ms > r.ms ? last : r), null)?.key ?? null;
	});
	const problem = $derived.by(() => {
		if (!info) return "";
		if (rows.some((r) => !r.title.trim())) return "Every chapter needs a title.";
		if (rows.some((r) => parse(r.time) === null)) return "Write the times as 1:02:03.";
		if (rows.some((r) => r.ms >= info!.durationMs)) return `The audiobook ends at ${formatClock(info.durationMs)}.`;
		if (new Set(rows.map((r) => r.ms)).size < rows.length) return "Two chapters start at the same time.";
		return "";
	});

	$effect(() => {
		const open = id;
		untrack(() => {
			info = null;
			rows = [];
			saving = false;
			if (open !== null) void load(open);
		});
	});

	function row(title: string, ms: number, unsure = false): Row {
		return { key: ++next, title, ms, time: formatClock(ms), unsure };
	}

	async function load(open: number) {
		try {
			const found = await api.audiobook(open);
			if (open !== id) return;
			info = found;
			const list = found.chapters.map((c) => row(c.title, c.startMs, c.unsure));
			rows = list.length ? list : [row(found.title, 0)];
		} catch (e) {
			lib.fail("Could not load the chapters", e);
			imports.editing = null;
		}
	}

	function parse(text: string) {
		const parts = text.trim().split(":");
		if (parts.length > 3 || !parts.every((p, n) => /^\d+$/.test(p) && (n === 0 || Number(p) < 60))) return null;
		return parts.reduce((total, p) => total * 60 + Number(p), 0) * 1000;
	}

	function retime(r: Row) {
		const ms = parse(r.time);
		if (ms === null || r.time === formatClock(r.ms)) return;
		r.ms = ms;
		r.unsure = false;
	}

	function here(r: Row) {
		r.ms = Math.round(player.position);
		r.time = formatClock(r.ms);
		r.unsure = false;
	}

	function sort() {
		rows.sort((a, b) => a.ms - b.ms);
	}

	function add() {
		const last = rows[rows.length - 1]?.ms ?? 0;
		const ms = loaded ? Math.round(player.position) : Math.min(last + 60_000, (info?.durationMs ?? 0) - 1000);
		rows.push(row("", ms));
		sort();
	}

	function remove(r: Row) {
		rows = rows.filter((other) => other.key !== r.key);
		if (rows[0]) Object.assign(rows[0], { ms: 0, time: formatClock(0) });
	}

	function play(r: Row) {
		if (playing === r.key && player.playing) return player.pause();
		const entry = lib.books.find((b) => b.audiobookId === id);
		if (loaded) {
			player.seek(r.ms);
			player.play();
		} else if (entry) void player.open(entry, r.ms);
	}

	async function save() {
		if (id === null || problem) return;
		saving = true;
		sort();
		const done = await imports.save(id, rows.map((r) => ({ title: r.title.trim(), startMs: r.ms, unsure: false })));
		saving = false;
		if (done) imports.editing = null;
	}
</script>

<Dialog.Root bind:open={() => id !== null, (open) => !open && (imports.editing = null)}>
	<Dialog.Content class="flex max-h-[min(90dvh,780px)] flex-col gap-0 overflow-hidden p-0 sm:max-w-2xl">
		<header class="border-b py-3.5 pr-14 pl-6">
			<Dialog.Title>Chapters</Dialog.Title>
			<Dialog.Description class="mt-0.5 truncate text-xs text-muted-foreground">
				{info ? `${info.title} · ${plural(rows.length, "chapter")} · ${formatClock(info.durationMs)}` : "Loading"}
			</Dialog.Description>
		</header>
		{#if unsure}
			<p class="flex items-start gap-2 border-b bg-soft px-6 py-2.5 text-[13px] text-soft-foreground">
				<TriangleAlert class="mt-0.5 size-4 shrink-0" />
				{unsure === 1 ? "The marked start may be off. Play it to check." : `The ${unsure} marked starts may be off. Play them to check.`}
			</p>
		{/if}
		<div class="thin-scroll min-h-48 flex-1 overflow-y-auto px-4 py-3">
			{#if !info}
				<div class="flex h-40 items-center justify-center text-muted-foreground"><LoaderCircle class="animate-spin" /></div>
			{:else}
				<ol class="space-y-1">
					{#each rows as r, n (r.key)}
						<li class={cn("flex items-center gap-1.5 rounded-lg px-2 py-1", playing === r.key && "bg-accent/60")}>
							<Button
								size="icon-sm"
								variant="ghost"
								aria-label={playing === r.key && player.playing ? "Pause" : `Play from ${r.time}`}
								title={playing === r.key && player.playing ? "Pause" : `Play from ${r.time}`}
								onclick={() => play(r)}
							>
								{#if playing === r.key && player.playing}<Pause />{:else}<Play />{/if}
							</Button>
							<Input class="h-8 min-w-0 flex-1" bind:value={r.title} aria-label="Title of chapter {n + 1}" autocomplete="off" />
							{#if r.unsure}
								<span title="This start may be off"><TriangleAlert class="size-4 shrink-0 text-ribbon" aria-label="This start may be off" /></span>
							{/if}
							<Input
								class="h-8 w-20 shrink-0 text-right tabular-nums"
								bind:value={r.time}
								disabled={n === 0}
								aria-label="Start of chapter {n + 1}"
								aria-invalid={parse(r.time) === null}
								oninput={() => retime(r)}
								onchange={sort}
							/>
							<Button
								size="icon-sm"
								variant="ghost"
								aria-label="Start at the player's position"
								title="Start at the player's position"
								disabled={!loaded || n === 0}
								onclick={() => here(r)}
							>
								<MapPin />
							</Button>
							<Button size="icon-sm" variant="ghost" aria-label="Delete this chapter" title="Delete this chapter" disabled={rows.length < 2} onclick={() => remove(r)}>
								<Trash />
							</Button>
						</li>
					{/each}
				</ol>
			{/if}
		</div>
		<footer class="flex flex-wrap items-center gap-2 border-t px-6 py-3">
			<Button variant="outline" size="sm" disabled={!info} onclick={add}>
				<Plus />Add {loaded ? `at ${formatClock(player.position)}` : "chapter"}
			</Button>
			<span class="min-w-0 flex-1 text-xs text-destructive" role="status">{problem}</span>
			<Button variant="ghost" onclick={() => (imports.editing = null)}>Cancel</Button>
			<Button disabled={!info || saving || !!problem} onclick={save}>{#if saving}<LoaderCircle class="animate-spin" />{/if}Save</Button>
		</footer>
	</Dialog.Content>
</Dialog.Root>
