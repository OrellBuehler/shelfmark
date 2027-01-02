<script lang="ts">
	import { untrack, type Snippet } from "svelte";
	import { toast } from "svelte-sonner";
	import { api, type NameKind, type NamePreview, type Naming } from "#lib/api";
	import { Button } from "#lib/components/ui/button";
	import { Input } from "#lib/components/ui/input";
	import * as Select from "#lib/components/ui/select";
	import { errorMessage } from "#lib/format";
	import RenameDialog from "./RenameDialog.svelte";

	const PRESETS = {
		ebooks: [
			{ label: "calibre's own names", template: null },
			{ label: "Author, series and title", template: "{author}/{series} {series_index:00} - {title} ({id})/{title} - {author}" },
			{ label: "Surname first, title", template: "{author_sort}/{title} ({id})/{title} - {author}" }
		],
		audiobooks: [
			{ label: "Keep the names as they are", template: null },
			{ label: "Author, series and title", template: "{author}/{series}/{series_index:00} - {title}/{title}" },
			{ label: "Author and title", template: "{author}/{title}/{title}" },
			{ label: "Author, title and Audible ID", template: "{author}/{title} [{asin}]/{title} [{asin}]" }
		]
	};

	const PLACEHOLDERS = {
		ebooks: ["title", "title_sort", "author", "authors", "author_sort", "series", "series_index:00", "year", "publisher", "language", "isbn"],
		audiobooks: ["title", "subtitle", "author", "authors", "narrator", "narrators", "series", "series_index:00", "year", "publisher", "language", "isbn", "asin", "track:00"]
	};

	let {
		kind,
		saved,
		ready = true,
		onsaved,
		children
	}: { kind: NameKind; saved: string | null; ready?: boolean; onsaved: (naming: Naming) => void; children?: Snippet } = $props();

	let text = $state(untrack(() => saved));
	let input = $state<HTMLInputElement | null>(null);
	let preview = $state.raw<NamePreview | null>(null);
	let error = $state("");
	let busy = $state(false);
	let renaming = $state(false);
	let asked = 0;

	const presets = $derived(PRESETS[kind]);
	const preset = $derived(presets.find((p) => p.template === (text?.trim() ?? null)));
	const changed = $derived((text?.trim() ?? null) !== saved);
	const title = $derived(kind === "ebooks" ? "Ebooks" : "Audiobooks");

	$effect(() => {
		const template = text;
		const timer = setTimeout(() => void show(template), 200);
		return () => clearTimeout(timer);
	});

	async function show(template: string | null) {
		const mine = ++asked;
		try {
			const next = await api.namingPreview(kind, template);
			if (mine !== asked) return;
			preview = next;
			error = next.problem ?? "";
		} catch (e) {
			if (mine === asked) error = errorMessage(e);
		}
	}

	async function save() {
		busy = true;
		try {
			const naming = await api.setNaming(kind, text?.trim() ?? null);
			text = kind === "ebooks" ? naming.ebooks : naming.audiobooks;
			onsaved(naming);
			toast.success("File names saved");
		} catch (e) {
			error = errorMessage(e);
		} finally {
			busy = false;
		}
	}

	function insert(placeholder: string) {
		if (!input) return;
		const end = input.value.length;
		input.setRangeText(`{${placeholder}}`, input.selectionStart ?? end, input.selectionEnd ?? end, "end");
		text = input.value;
		input.focus();
	}
</script>

<section class="space-y-3 rounded-2xl bg-card p-4" aria-label={title}>
	<div class="flex flex-wrap items-center gap-3">
		<h3 class="min-w-32 flex-1 text-sm font-medium">{title}</h3>
		<Select.Root type="single" value={String(preset ? presets.indexOf(preset) : -1)} onValueChange={(v) => (text = presets[Number(v)].template)}>
			<Select.Trigger size="sm" class="w-full sm:w-64" aria-label="Names for {title.toLowerCase()}">
				<span class="truncate">{preset?.label ?? "Your own template"}</span>
			</Select.Trigger>
			<Select.Content>
				{#each presets as p, i (p.label)}
					<Select.Item value={String(i)} label={p.label}>{p.label}</Select.Item>
				{/each}
			</Select.Content>
		</Select.Root>
	</div>

	{#if text !== null}
		<div class="space-y-2">
			<Input
				bind:ref={input}
				class="font-mono text-[13px] md:text-[13px]"
				aria-label="Template for {title.toLowerCase()}"
				aria-invalid={!!error}
				autocapitalize="off"
				autocomplete="off"
				spellcheck={false}
				bind:value={text}
			/>
			<div class="flex flex-wrap gap-1" role="group" aria-label="Placeholders">
				{#each PLACEHOLDERS[kind] as placeholder (placeholder)}
					<button
						type="button"
						class="rounded-md bg-muted px-1.5 py-0.5 font-mono text-[11px] text-muted-foreground outline-none hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
						onmousedown={(e) => e.preventDefault()}
						onclick={() => insert(placeholder)}
					>
						{`{${placeholder}}`}
					</button>
				{/each}
			</div>
			<p class="text-xs text-muted-foreground">
				A / starts a new folder. Text inside {"< >"} is left out when a value in it is missing, such as {"<{series}, >"}.
				{#if kind === "ebooks"}
					calibre needs two folders, and the second one has to end in {"({id})"}.
				{:else}
					Audiobooks with several files get a track number.
				{/if}
			</p>
		</div>
	{/if}

	{#if error}
		<p class="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-[13px] break-words text-destructive" role="alert">{error}</p>
	{:else if preview?.samples.length}
		<div class="space-y-1.5">
			<p class="text-xs text-muted-foreground">Examples</p>
			<ul class="space-y-1.5">
				{#each preview.samples as sample, i (i)}
					<li class="rounded-md bg-muted/60 px-2.5 py-1.5 font-mono text-[11px] break-words">{sample.to}</li>
				{/each}
			</ul>
		</div>
	{/if}

	{@render children?.()}

	<div class="flex flex-wrap items-center gap-2">
		<Button size="sm" disabled={busy || !changed || !!error} onclick={save}>Save</Button>
		{#if changed}<Button size="sm" variant="ghost" disabled={busy} onclick={() => (text = saved)}>Undo</Button>{/if}
		<Button
			size="sm"
			variant="outline"
			class="ml-auto"
			disabled={busy || changed || !ready || (kind === "audiobooks" && !saved)}
			onclick={() => (renaming = true)}
		>
			Rename existing files…
		</Button>
	</div>
</section>

<RenameDialog bind:open={renaming} {kind} />
