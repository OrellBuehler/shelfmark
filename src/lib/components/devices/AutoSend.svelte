<script lang="ts">
	import X from "@lucide/svelte/icons/x";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import { toast } from "svelte-sonner";
	import { api } from "#lib/api";
	import Autocomplete from "#lib/components/edit/Autocomplete.svelte";
	import { Button } from "#lib/components/ui/button";
	import { Input } from "#lib/components/ui/input";
	import * as Select from "#lib/components/ui/select";
	import { errorMessage, plural } from "#lib/format";
	import { kindle, type RuleField, type RuleMatch, type SendRules } from "#lib/kindle";
	import { cn } from "#lib/utils";

	type Mode = "off" | "all" | "chosen";

	let {
		target,
		name,
		auto,
		rules,
		allowKeep = false,
		label = "Sends automatically",
		busy = false,
		onchange
	}: {
		target: string;
		name: string;
		auto: boolean;
		rules: SendRules | null | undefined;
		allowKeep?: boolean;
		label?: string;
		busy?: boolean;
		onchange: () => Promise<unknown>;
	} = $props();

	const MODES: { value: Mode; label: string }[] = [
		{ value: "off", label: "Off" },
		{ value: "all", label: "Every new book" },
		{ value: "chosen", label: "Chosen books" }
	];
	const FIELDS: Record<RuleField, { label: string; prefix: string; completion: "series" | "authors" | "tags" }> = {
		series: { label: "Series", prefix: "in", completion: "series" },
		author: { label: "Author", prefix: "by", completion: "authors" },
		tag: { label: "Tag", prefix: "tagged", completion: "tags" }
	};
	const MAX_ENTRIES = 50;

	let editing = $state(false);
	let saving = $state(false);
	let error = $state("");
	let mode = $state<Mode>("off");
	let entries = $state.raw<RuleMatch[]>([]);
	let keeps = $state("new");
	let keep = $state<number | null>(5);
	let field = $state<RuleField>("series");
	let draft = $state("");
	let options = $state.raw<Partial<Record<RuleField, string[]>>>({});

	const keeping = $derived(allowKeep && keeps === "keep");
	const keepValid = $derived(Number.isInteger(keep) && Number(keep) >= 1 && Number(keep) <= 50);
	const valid = $derived(mode !== "chosen" || (keeping ? keepValid : entries.length > 0 || !!draft.trim()));
	const chosen = $derived(entries.filter((e) => e.field === field).map((e) => e.value));
	const stored = $derived(unique(rules?.match ?? []));
	const summary = $derived(describe());

	function unique(list: RuleMatch[]) {
		const key = (e: RuleMatch) => `${e.field}:${e.value.trim().toLowerCase()}`;
		return list.filter((e, i) => list.findIndex((other) => key(other) === key(e)) === i);
	}

	function describe() {
		if (!auto) return "Off";
		if (!rules || (!rules.keep && !stored.length)) return "Every new book";
		const items = stored.map((m) => `${FIELDS[m.field].prefix} ${m.value}`);
		const which = items.length > 2 ? `${items.slice(0, 2).join(", ")} or ${items.length - 2} more` : items.join(" or ");
		if (!rules.keep) return `New books ${which}`;
		return `Keeps ${plural(rules.keep, "unread book")} on it${which ? `, ${which}` : ""}`;
	}

	function edit() {
		if (editing) {
			editing = false;
			return;
		}
		mode = !auto ? "off" : rules ? "chosen" : "all";
		entries = stored;
		keeps = rules?.keep ? "keep" : "new";
		keep = rules?.keep ?? 5;
		draft = "";
		error = "";
		editing = true;
		void suggestions();
	}

	async function suggestions() {
		const fields = Object.keys(FIELDS) as RuleField[];
		const found = await Promise.allSettled(fields.map((f) => api.completions(FIELDS[f].completion)));
		options = Object.fromEntries(fields.map((f, i) => [f, found[i].status === "fulfilled" ? found[i].value : []]));
	}

	function add(text = draft) {
		const value = text.trim().slice(0, 200);
		draft = "";
		if (!value || entries.length >= MAX_ENTRIES) return;
		if (entries.some((e) => e.field === field && e.value.toLowerCase() === value.toLowerCase())) return;
		entries = [...entries, { field, value }];
	}

	async function apply(next: SendRules | null) {
		const wasOn = auto;
		if (mode === "off") {
			if (wasOn) await kindle.setAuto(target, false);
			return;
		}
		await kindle.setRules(target, next);
		if (!wasOn) await kindle.setAuto(target, true);
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (saving || !valid) return;
		if (mode === "chosen") add();
		const next = mode === "chosen" ? { match: entries, keep: keeping ? Number(keep) : null } : null;
		saving = true;
		error = "";
		try {
			await apply(next);
			editing = false;
			toast.success("Automatic sending saved");
		} catch (err) {
			error = errorMessage(err);
		} finally {
			await onchange();
			saving = false;
		}
	}
</script>

<div class="w-full space-y-2">
	<div class="flex items-start gap-2 text-[13px]">
		<p class="min-w-0 flex-1 break-words">
			<span class="text-muted-foreground">{label}:</span>
			{summary}
		</p>
		<Button size="xs" variant="outline" aria-label="Change automatic sending for {name}" aria-expanded={editing} disabled={busy || saving} onclick={edit}>Change</Button>
	</div>

	{#if editing}
		<form class="space-y-3 rounded-md border p-3 text-[13px]" onsubmit={save} aria-label="Automatic sending for {name}">
			<div class="flex w-fit max-w-full flex-wrap rounded-md bg-muted p-0.5" role="group" aria-label="What is sent">
				{#each MODES as m (m.value)}
					<button
						type="button"
						class={cn(
							"rounded px-2.5 py-1 text-xs outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring",
							mode === m.value ? "bg-background font-medium shadow-sm" : "text-muted-foreground hover:text-foreground"
						)}
						aria-pressed={mode === m.value}
						onclick={() => (mode = m.value)}
					>
						{m.label}
					</button>
				{/each}
			</div>

			{#if mode === "chosen"}
				{#if entries.length}
					<ul class="flex flex-wrap gap-1.5" aria-label="Chosen series, authors and tags">
						{#each entries as entry, i (`${entry.field}:${entry.value}`)}
							<li class="inline-flex max-w-full items-center gap-0.5 rounded-md bg-secondary py-0.5 pr-0.5 pl-2 text-xs font-medium text-secondary-foreground">
								<span class="truncate">{FIELDS[entry.field].label}: {entry.value}</span>
								<button
									type="button"
									class="grid size-5 shrink-0 place-items-center rounded-sm text-muted-foreground outline-none hover:bg-foreground/10 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
									aria-label="Remove {FIELDS[entry.field].label.toLowerCase()} {entry.value}"
									onclick={() => (entries = entries.filter((_, j) => j !== i))}
								>
									<X class="size-3" />
								</button>
							</li>
						{/each}
					</ul>
				{/if}

				<div class="flex flex-wrap items-center gap-2">
					<Select.Root
						type="single"
						value={field}
						onValueChange={(v) => {
							field = v as RuleField;
							draft = "";
						}}
					>
						<Select.Trigger class="w-28" size="sm" aria-label="Kind of entry">
							<span class="truncate">{FIELDS[field].label}</span>
						</Select.Trigger>
						<Select.Content>
							{#each Object.entries(FIELDS) as [value, f] (value)}
								<Select.Item {value} label={f.label}>{f.label}</Select.Item>
							{/each}
						</Select.Content>
					</Select.Root>
					<div class="flex min-w-64 flex-1 items-center gap-2">
						<div class="min-w-0 flex-1">
							<label class="sr-only" for="rule-{target}">{FIELDS[field].label} to add</label>
							<Autocomplete
								id="rule-{target}"
								bind:value={draft}
								class="h-8 text-[13px]"
								options={options[field] ?? []}
								exclude={chosen}
								placeholder="{FIELDS[field].label} name"
								disabled={entries.length >= MAX_ENTRIES}
								onpick={add}
								onsubmit={add}
							/>
						</div>
						<Button size="sm" variant="outline" disabled={!draft.trim() || entries.length >= MAX_ENTRIES} onclick={() => add()}>Add</Button>
					</div>
				</div>

				{#if allowKeep}
					<fieldset class="space-y-1.5">
						<legend class="sr-only">How books are sent</legend>
						<label class="flex items-center gap-2">
							<input type="radio" class="accent-primary" name="keeps-{target}" value="new" bind:group={keeps} />
							New books that match
						</label>
						<div class="flex items-start gap-2">
							<input id="keep-{target}" type="radio" class="mt-2.5 accent-primary" name="keeps-{target}" value="keep" bind:group={keeps} />
							<p class="min-w-0 leading-8">
								<label for="keep-{target}">Keep the next</label>
								<Input type="number" class="mx-1 h-7 w-16 md:text-[13px]" min="1" max="50" step="1" aria-label="Number of unread books" bind:value={keep} onfocus={() => (keeps = "keep")} />
								<label for="keep-{target}">unread books on it</label>
							</p>
						</div>
					</fieldset>
				{/if}

				<p class="text-xs text-muted-foreground">
					{#if keeping}
						{entries.length ? "Books from the whole library that match any entry count. Series you have started come first." : "With nothing added, any book in the library counts. Series you have started come first."}
					{:else}
						{entries.length ? "A new book is sent if it matches any entry." : "Add at least one series, author or tag."}
					{/if}
				</p>
			{/if}

			{#if mode !== "off"}
				<p class="text-xs text-muted-foreground">A rule never sends a book twice, even after you remove it.</p>
			{/if}

			{#if error}
				<p class="text-xs text-destructive" role="alert">{error}</p>
			{/if}

			<div class="flex gap-2">
				<Button type="submit" size="sm" disabled={busy || saving || !valid}>
					{#if saving}<LoaderCircle class="animate-spin" />{/if}
					Save
				</Button>
				<Button size="sm" variant="ghost" onclick={() => (editing = false)}>Cancel</Button>
			</div>
		</form>
	{/if}
</div>
