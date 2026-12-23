<script lang="ts" module>
	import { languageName, plural } from "#lib/format";
	import type { CatalogueEntry, DeviceDictionary } from "#lib/look";
	import type { ReaderSettings } from "#lib/profiles";

	export type Chosen = NonNullable<NonNullable<ReaderSettings["dictionaries"]>["use"]>[number];

	export const MAX_CHOSEN = 50;

	const OLD_CODES: Record<string, string> = { hbs: "sh", tgl: "tl" };

	export function listedAs(c: { name: string; from: string; to: string }): Chosen {
		return { name: c.name, catalogue: { from: c.from, to: c.to } };
	}

	export function choiceOf(d: DeviceDictionary): Chosen {
		return d.catalogue ? listedAs(d.catalogue) : { name: d.name };
	}

	export function choiceKey(entry: Chosen) {
		return JSON.stringify([entry.name, entry.catalogue?.from, entry.catalogue?.to]);
	}

	export function sameChoice(a: Chosen, b: Chosen) {
		return choiceKey(a) === choiceKey(b);
	}

	function speaks(language: string | null, from: string, to: string) {
		if (!language) return null;
		const same = (tag: string, code: string) =>
			[code, OLD_CODES[code] ?? Intl.getCanonicalLocales(code)[0]].some((c) => c.toLowerCase() === tag.toLowerCase());
		const [first, second] = language.split("-");
		return second ? same(first, from) && same(second, to) : from === to && same(first, from);
	}

	export function matching(entry: Chosen, installed: DeviceDictionary[], list: CatalogueEntry[]) {
		const want = entry.catalogue;
		if (!want) return installed.filter((d) => d.name === entry.name);
		const ours = installed.filter((d) => d.catalogue && sameChoice(choiceOf(d), entry));
		if (ours.length) return ours;
		const named = list.filter((c) => c.name === entry.name).length;
		return installed.filter((d) => {
			if (d.name !== entry.name) return false;
			const same = speaks(d.language, want.from, want.to);
			return same === true || (same === null && named === 1);
		});
	}

	export function languages(d: DeviceDictionary | null | undefined, key: { from: string; to: string } | null | undefined) {
		const codes = key ? [key.from, key.to] : d?.catalogue ? [d.catalogue.from, d.catalogue.to] : (d?.language?.split("-") ?? []);
		return codes.filter(Boolean).map(languageName);
	}

	export function pair(names: string[]) {
		return [...new Set(names)].join(" → ");
	}

	export function words(count: number | null | undefined) {
		return count ? plural(count, "word") : "";
	}

	export function spoken(name: string, names: string[], extra: string) {
		return [name, [...new Set(names)].join(" to "), extra].filter(Boolean).join(", ");
	}
</script>

<script lang="ts">
	import Check from "@lucide/svelte/icons/check";
	import Plus from "@lucide/svelte/icons/plus";
	import { Button } from "#lib/components/ui/button";
	import * as Dialog from "#lib/components/ui/dialog";
	import { Input } from "#lib/components/ui/input";
	import * as Select from "#lib/components/ui/select";
	import type { Catalogue } from "#lib/look";

	let {
		installed,
		catalogue,
		error,
		device,
		chosen,
		ontoggle,
		onretry,
		onclose
	}: {
		installed: DeviceDictionary[] | null;
		catalogue: Catalogue | null;
		error: string;
		device: string;
		chosen: Chosen[];
		ontoggle: (entry: Chosen) => void;
		onretry: () => void;
		onclose: () => void;
	} = $props();

	const PAGE = 100;
	const ANY = "Any language";

	let query = $state("");
	let language = $state(ANY);
	let limit = $state(PAGE);

	type Row = { key: string; name: string; entry: Chosen; languages: string[]; details: string; label: string; text: string };

	function row(key: string, name: string, entry: Chosen, names: string[], extra: string, details: string[]): Row {
		return {
			key,
			name,
			entry,
			languages: names,
			details: [pair(names), ...details].filter(Boolean).join(" · "),
			label: spoken(name, names, extra),
			text: [name, ...names].join(" ").toLowerCase()
		};
	}

	const local = $derived(
		(installed ?? []).map((d, i) => row(`local-${i}`, d.name, choiceOf(d), languages(d, null), words(d.words), [words(d.words), d.enabled ? "switched on" : ""]))
	);
	const listed = $derived.by(() => {
		const all = catalogue?.dictionaries ?? [];
		const found = new Map<string, Row>();
		for (const c of all) {
			const entry = listedAs(c);
			const key = choiceKey(entry);
			if (found.has(key)) continue;
			const here = matching(entry, installed ?? [], all).length;
			found.set(key, row(key, c.name, entry, languages(null, c), words(c.words) || (c.license ?? ""), [words(c.words), c.license ?? "", here ? `on ${device}` : ""]));
		}
		return [...found.values()];
	});
	const options = $derived([...new Set([...local, ...listed].flatMap((r) => r.languages))].sort((a, b) => a.localeCompare(b)));
	const shownLocal = $derived(local.filter(fits));
	const shownListed = $derived(listed.filter(fits));
	const full = $derived(chosen.length >= MAX_CHOSEN);

	function fits(r: Row) {
		if (language !== ANY && !r.languages.includes(language)) return false;
		return query
			.toLowerCase()
			.split(/\s+/)
			.filter(Boolean)
			.every((w) => r.text.includes(w));
	}
</script>

{#snippet rows(list: Row[])}
	<ul class="divide-y">
		{#each list as r (r.key)}
			{@const added = chosen.some((c) => sameChoice(c, r.entry))}
			<li class="flex items-center gap-3 px-4 py-2">
				<div class="min-w-0 flex-1">
					<p class="text-[13px] font-medium [overflow-wrap:anywhere]">{r.name}</p>
					{#if r.details}<p class="text-xs text-muted-foreground [overflow-wrap:anywhere]">{r.details}</p>{/if}
				</div>
				<Button
					size="xs"
					variant={added ? "secondary" : "outline"}
					aria-label="Add {r.label}"
					aria-pressed={added}
					disabled={!added && full}
					onclick={() => ontoggle(r.entry)}
				>
					{#if added}<Check />Added{:else}<Plus />Add{/if}
				</Button>
			</li>
		{/each}
	</ul>
{/snippet}

<Dialog.Root open onOpenChange={(o) => !o && onclose()}>
	<Dialog.Content class="flex h-[min(90dvh,720px)] max-w-[calc(100%-1rem)] flex-col gap-0 overflow-hidden p-0 sm:max-w-xl">
		<header class="space-y-1 border-b py-3 pr-14 pl-4">
			<Dialog.Title class="text-base font-semibold">Add dictionary</Dialog.Title>
			<Dialog.Description class="text-xs text-muted-foreground">Installed on {device}, or from KOReader's download list.</Dialog.Description>
		</header>

		<div class="flex flex-wrap items-center gap-2 border-b px-4 py-3">
			<Input
				type="search"
				class="h-8 min-w-48 flex-1"
				placeholder="Search name or language"
				aria-label="Search dictionaries"
				autocomplete="off"
				spellcheck={false}
				bind:value={query}
				oninput={() => (limit = PAGE)}
			/>
			<Select.Root
				type="single"
				value={language}
				onValueChange={(v) => {
					language = v || ANY;
					limit = PAGE;
				}}
			>
				<Select.Trigger class="w-44" size="sm" aria-label="Language">
					<span class="truncate">{language}</span>
				</Select.Trigger>
				<Select.Content class="max-h-72">
					<Select.Item value={ANY} label={ANY}>{ANY}</Select.Item>
					{#each options as name (name)}
						<Select.Item value={name} label={name}>{name}</Select.Item>
					{/each}
				</Select.Content>
			</Select.Root>
		</div>

		<div class="thin-scroll min-h-0 flex-1 overflow-y-auto">
			<section aria-label="Installed on {device}">
				<h3 class="sticky top-0 z-10 border-b bg-popover px-4 py-1.5 text-xs font-semibold">Installed on {device}</h3>
				{#if !installed}
					<p class="px-4 py-3 text-xs text-muted-foreground">{device} has not reported its dictionaries yet. They show here after its next sync.</p>
				{:else if !shownLocal.length}
					<p class="px-4 py-3 text-xs text-muted-foreground">{installed.length ? "Nothing installed matches" : "No dictionaries installed"}</p>
				{:else}
					{@render rows(shownLocal)}
				{/if}
			</section>

			<section aria-label="KOReader's download list">
				<h3 class="sticky top-0 z-10 border-y bg-popover px-4 py-1.5 text-xs font-semibold">
					KOReader's download list
					{#if listed.length}
						<span class="font-normal text-muted-foreground tabular-nums">
							{shownListed.length === listed.length ? listed.length.toLocaleString() : `${shownListed.length.toLocaleString()} of ${listed.length.toLocaleString()}`}
						</span>
					{/if}
				</h3>
				{#if error}
					<div class="space-y-2 px-4 py-3">
						<p class="text-xs text-destructive" role="alert">{error}</p>
						<Button size="xs" variant="outline" onclick={onretry}>Try again</Button>
					</div>
				{:else if !catalogue}
					<div class="space-y-2 p-4">
						{#each Array(4) as _, i (i)}
							<div class="h-8 animate-pulse rounded-md bg-muted"></div>
						{/each}
					</div>
				{:else if !listed.length}
					<p class="px-4 py-3 text-xs text-muted-foreground">No device has reported KOReader's download list yet. It arrives with a KOReader device's next sync.</p>
				{:else if !shownListed.length}
					<p class="px-4 py-3 text-xs text-muted-foreground">Nothing in the list matches</p>
				{:else}
					{@render rows(shownListed.slice(0, limit))}
					{#if shownListed.length > limit}
						<div class="border-t px-4 py-3">
							<Button size="sm" variant="outline" onclick={() => (limit += PAGE)}>Show more</Button>
						</div>
					{/if}
				{/if}
			</section>
		</div>

		<footer class="flex items-center gap-2 border-t px-4 py-3">
			<span class="min-w-0 flex-1 text-xs text-muted-foreground tabular-nums" aria-live="polite">
				{full ? `A set holds up to ${MAX_CHOSEN} dictionaries` : `${chosen.length} chosen`}
			</span>
			<Button size="sm" onclick={onclose}>Done</Button>
		</footer>
	</Dialog.Content>
</Dialog.Root>
