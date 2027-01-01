<script lang="ts">
	import * as AlertDialog from "#lib/components/ui/alert-dialog";
	import { Checkbox } from "#lib/components/ui/checkbox";
	import { formatSize, plural } from "#lib/format";
	import { imports } from "#lib/stores/imports.svelte";

	let deleteOriginals = $state(false);

	const asked = $derived(imports.question);

	$effect(() => {
		if (asked) deleteOriginals = false;
	});
</script>

<AlertDialog.Root bind:open={() => asked !== null, (open) => !open && (imports.question = null)}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title>{asked?.kind === "convert" ? "Convert to M4B?" : "Find the chapters?"}</AlertDialog.Title>
			<AlertDialog.Description>
				{#if asked?.kind === "convert"}
					The MP3 files of "{asked.title}" become one M4B file with chapters. Your listening position is kept.
				{:else if asked}
					The chapters of "{asked.title}" are searched in the recording, with the linked e-book if it has one.
					{#if asked.chapters > 1}
						<strong class="font-medium text-foreground">The {plural(asked.chapters, "chapter")} it has now will be replaced.</strong>
					{/if}
				{/if}
				{#if imports.status.downloadSize}
					The server downloads the speech recognition first ({formatSize(imports.status.downloadSize)}).
				{/if}
			</AlertDialog.Description>
		</AlertDialog.Header>
		{#if asked?.kind === "convert"}
			<label class="flex items-start gap-2.5 text-[13px]">
				<Checkbox bind:checked={deleteOriginals} class="mt-0.5" />
				<span>
					Delete the MP3 files afterwards
					<span class="block text-xs text-muted-foreground">Otherwise they move to a hidden folder ".originals" next to the M4B file.</span>
				</span>
			</label>
		{/if}
		<AlertDialog.Footer>
			<AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
			<AlertDialog.Action onclick={() => imports.answer(deleteOriginals)}>{asked?.kind === "convert" ? "Convert" : "Find chapters"}</AlertDialog.Action>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>
