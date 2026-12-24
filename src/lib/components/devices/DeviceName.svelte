<script lang="ts">
	import Check from "@lucide/svelte/icons/check";
	import Pencil from "@lucide/svelte/icons/pencil";
	import X from "@lucide/svelte/icons/x";
	import { tick } from "svelte";
	import { Button } from "#lib/components/ui/button";
	import { Input } from "#lib/components/ui/input";
	import { errorMessage } from "#lib/format";
	import { kindle } from "#lib/kindle";

	let { id, name, busy, onchange }: { id: number; name: string; busy: boolean; onchange: () => Promise<unknown> } = $props();

	let editing = $state(false);
	let saving = $state(false);
	let draft = $state("");
	let error = $state("");
	let input = $state<HTMLInputElement | null>(null);
	let pencil = $state<HTMLButtonElement | null>(null);

	async function start() {
		draft = name;
		error = "";
		editing = true;
		await tick();
		input?.select();
	}

	async function close() {
		editing = false;
		error = "";
		await tick();
		pencil?.focus();
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		const next = draft.trim();
		if (!next || saving) return;
		if (next === name) return close();
		saving = true;
		error = "";
		try {
			await kindle.renameDevice(id, next);
			await onchange();
			await close();
		} catch (err) {
			error = errorMessage(err);
		} finally {
			saving = false;
		}
	}

	function onkeydown(e: KeyboardEvent) {
		if (e.key !== "Escape") return;
		e.preventDefault();
		void close();
	}
</script>

{#if editing}
	<form class="flex w-full flex-wrap items-center gap-1" onsubmit={save}>
		<Input bind:ref={input} bind:value={draft} class="h-7 min-w-0 flex-1 md:text-sm" maxlength={64} autocomplete="off" aria-label="Name of the device" {onkeydown} />
		<Button type="submit" size="icon-xs" variant="ghost" aria-label="Save name" title="Save" disabled={saving || !draft.trim()}><Check /></Button>
		<Button size="icon-xs" variant="ghost" aria-label="Cancel renaming" title="Cancel" onclick={close}><X /></Button>
		{#if error}<p class="w-full text-xs text-destructive" role="alert">{error}</p>{/if}
	</form>
{:else}
	<div class="flex min-w-0 items-center gap-1">
		<h2 class="truncate text-base font-semibold">{name}</h2>
		<Button bind:ref={pencil} size="icon-xs" variant="ghost" class="text-muted-foreground" aria-label="Rename {name}" title="Rename" disabled={busy} onclick={start}>
			<Pencil />
		</Button>
	</div>
{/if}
