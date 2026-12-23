<script lang="ts">
	import ArrowDown from "@lucide/svelte/icons/arrow-down";
	import ArrowUp from "@lucide/svelte/icons/arrow-up";
	import Plus from "@lucide/svelte/icons/plus";
	import X from "@lucide/svelte/icons/x";
	import { tick, untrack } from "svelte";
	import { Button } from "#lib/components/ui/button";
	import { Label } from "#lib/components/ui/label";
	import * as Select from "#lib/components/ui/select";
	import { errorMessage } from "#lib/format";
	import type { KindleDevice } from "#lib/kindle";
	import { look, type Catalogue, type DeviceLook } from "#lib/look";
	import { cn } from "#lib/utils";
	import DictionaryPicker, { choiceKey, languages, listedAs, matching, MAX_CHOSEN, pair, sameChoice, spoken, words, type Chosen } from "./DictionaryPicker.svelte";

	let {
		mode = $bindable(),
		list = $bindable(),
		device,
		readers,
		facts
	}: {
		mode: string;
		list: Chosen[];
		device: KindleDevice;
		readers: KindleDevice[];
		facts: DeviceLook | null;
	} = $props();

	const KEEP = "Leave as is";
	const CHOSEN = "The ones chosen here";

	let picking = $state(false);
	let lists = $state.raw<{ own: Catalogue; shown: Catalogue } | null>(null);
	let catalogueError = $state("");
	let announcement = $state("");
	let attempt = $state(0);
	let root: HTMLDivElement | undefined = $state();
	let add = $state<HTMLButtonElement | null>(null);

	const installed = $derived(facts?.look?.dictionaries ?? null);
	const current = $derived.by(() => {
		const names = facts?.look?.settings?.dictionaries?.use?.map((d) => d.name) ?? installed?.filter((d) => d.enabled).map((d) => d.name);
		if (!names) return "";
		if (!names.length) return "None";
		return names.length === 1 ? names[0] : `${names[0]} and ${names.length - 1} more`;
	});
	const wanted = $derived(mode === "chosen" || picking);
	const source = $derived([device.id, ...readers.filter((r) => r.id !== device.id).map((r) => r.id)].join(","));

	$effect(() => {
		void attempt;
		const ids = source.split(",").map(Number);
		if (!wanted) return;
		let stale = false;
		untrack(() => {
			lists = null;
			catalogueError = "";
		});
		void catalogues(ids).then(
			(found) => {
				if (!stale) lists = found;
			},
			(e) => {
				if (!stale) catalogueError = errorMessage(e);
			}
		);
		return () => {
			stale = true;
		};
	});

	async function catalogues([first, ...others]: number[]) {
		const own = await look.catalogue(first);
		let shown = own;
		for (const id of others) {
			if (shown.dictionaries.length) break;
			shown = await look.catalogue(id);
		}
		return { own, shown };
	}

	function details(entry: Chosen) {
		const all = lists?.shown.dictionaries ?? [];
		const here = matching(entry, installed ?? [], all)[0];
		const listed = entry.catalogue ? all.find((c) => sameChoice(listedAs(c), entry)) : undefined;
		const names = languages(here, entry.catalogue);
		const count = words(here?.words ?? listed?.words);
		return {
			text: [pair(names), count, listed?.license ?? ""].filter(Boolean).join(" · "),
			label: spoken(entry.name, names, count || (listed?.license ?? ""))
		};
	}

	function presence(entry: Chosen) {
		if (!installed) return { text: `${device.name} has not reported its dictionaries yet`, missing: false };
		if (matching(entry, installed, lists?.shown.dictionaries ?? []).length) return { text: `On ${device.name}`, missing: false };
		if (!entry.catalogue) return { text: `Not on ${device.name}`, missing: true };
		if (!lists) return null;
		const offered = lists.own.dictionaries;
		if (offered.length && !offered.some((c) => sameChoice(listedAs(c), entry))) {
			return { text: `Not offered by KOReader on ${device.name}`, missing: true };
		}
		return { text: "Downloaded at the next sync", missing: false };
	}

	function toggle(entry: Chosen) {
		if (list.some((c) => sameChoice(c, entry))) list = list.filter((c) => !sameChoice(c, entry));
		else if (list.length < MAX_CHOSEN) list = [...list, entry];
	}

	async function move(index: number, by: number) {
		const to = index + by;
		if (to < 0 || to >= list.length) return;
		const next = [...list];
		const [entry] = next.splice(index, 1);
		next.splice(to, 0, entry);
		list = next;
		announcement = `${details(entry).label} is now number ${to + 1} of ${next.length}`;
		await tick();
		const row = root?.querySelector(`[data-row="${to}"]`);
		const same = row?.querySelector<HTMLButtonElement>(`[data-move="${by}"]`);
		(same?.disabled ? row?.querySelector<HTMLButtonElement>(`[data-move="${-by}"]`) : same)?.focus();
	}

	async function remove(index: number) {
		const entry = list[index];
		announcement = `${details(entry).label} removed`;
		list = list.filter((_, i) => i !== index);
		await tick();
		const rows = root?.querySelectorAll<HTMLButtonElement>("[data-remove]");
		(rows?.[Math.min(index, rows.length - 1)] ?? add)?.focus();
	}
</script>

<div bind:this={root} class="space-y-2">
	<div class="grid max-w-sm gap-1.5">
		<Label for="profile-dictionaries-use" class="text-xs">Dictionaries used</Label>
		<Select.Root type="single" value={mode} onValueChange={(v) => (mode = v)}>
			<Select.Trigger id="profile-dictionaries-use" class="w-full min-w-0" size="sm" aria-label="Dictionaries used">
				<span class={cn("min-w-0 truncate", !mode && "text-muted-foreground")}>
					{mode === "chosen" ? CHOSEN : current ? `${KEEP} · ${current}` : KEEP}
				</span>
			</Select.Trigger>
			<Select.Content>
				<Select.Item value="" label={KEEP}>{KEEP}</Select.Item>
				<Select.Item value="chosen" label={CHOSEN}>{CHOSEN}</Select.Item>
			</Select.Content>
		</Select.Root>
	</div>

	{#if mode === "chosen"}
		<p class="text-xs text-muted-foreground">The listed ones are switched on in this order, and all others off.</p>
		{#if list.length}
			<ol class="divide-y rounded-md border" aria-label="Chosen dictionaries">
				{#each list as entry, i (choiceKey(entry))}
					{@const info = details(entry)}
					{@const at = presence(entry)}
					<li class="flex items-center gap-2 py-2 pr-1.5 pl-3" data-row={i}>
						<span class="w-4 shrink-0 text-xs text-muted-foreground tabular-nums" aria-hidden="true">{i + 1}</span>
						<div class="min-w-0 flex-1">
							<p class="text-[13px] font-medium [overflow-wrap:anywhere]">{entry.name}</p>
							{#if info.text}<p class="text-xs text-muted-foreground [overflow-wrap:anywhere]">{info.text}</p>{/if}
							{#if at}<p class={cn("text-xs [overflow-wrap:anywhere]", at.missing ? "text-destructive" : "text-muted-foreground")}>{at.text}</p>{/if}
						</div>
						<div class="flex shrink-0">
							<Button size="icon-xs" variant="ghost" aria-label="Move {info.label} up" title="Move up" disabled={i === 0} data-move="-1" onclick={() => move(i, -1)}>
								<ArrowUp />
							</Button>
							<Button
								size="icon-xs"
								variant="ghost"
								aria-label="Move {info.label} down"
								title="Move down"
								disabled={i === list.length - 1}
								data-move="1"
								onclick={() => move(i, 1)}
							>
								<ArrowDown />
							</Button>
							<Button size="icon-xs" variant="ghost" aria-label="Remove {info.label}" title="Remove" data-remove onclick={() => remove(i)}>
								<X />
							</Button>
						</div>
					</li>
				{/each}
			</ol>
		{:else}
			<p class="text-xs text-muted-foreground">Nothing chosen yet, so the device's dictionaries stay as they are.</p>
		{/if}
		<Button bind:ref={add} size="sm" variant="outline" aria-haspopup="dialog" onclick={() => (picking = true)}><Plus />Add dictionary</Button>
		<p class="sr-only" aria-live="polite">{announcement}</p>
	{/if}
</div>

{#if picking}
	<DictionaryPicker
		{installed}
		catalogue={lists?.shown ?? null}
		error={catalogueError}
		device={device.name}
		chosen={list}
		ontoggle={toggle}
		onretry={() => attempt++}
		onclose={() => (picking = false)}
	/>
{/if}
