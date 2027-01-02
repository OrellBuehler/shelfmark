<script lang="ts">
	import { onMount } from "svelte";
	import { api, type Naming } from "#lib/api";
	import { Switch } from "#lib/components/ui/switch";
	import { baseName, errorMessage } from "#lib/format";
	import { audio } from "#lib/stores/audio.svelte";
	import NameTemplate from "./NameTemplate.svelte";

	let naming = $state.raw<Naming | null>(null);
	let error = $state("");

	const roots = $derived(audio.status.roots.filter((r) => r.enabled));

	onMount(async () => {
		try {
			naming = await api.naming();
		} catch (e) {
			error = errorMessage(e);
		}
	});
</script>

<div class="space-y-4">
	<h2 class="text-xl font-bold tracking-tight">File names</h2>
	<p class="text-[13px] text-muted-foreground">
		Shelfmark can name the folders and files of your books from their details. New and edited books follow the template by themselves, and you can rename the files you already have.
	</p>

	{#if error}
		<p class="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-[13px] break-words text-destructive" role="alert">{error}</p>
	{:else if naming}
		<NameTemplate kind="ebooks" saved={naming.ebooks} onsaved={(n) => (naming = n)} />
		<NameTemplate kind="audiobooks" saved={naming.audiobooks} ready={roots.some((r) => r.rename)} onsaved={(n) => (naming = n)}>
			{#if naming.audiobooks}
				<div class="space-y-2 border-t pt-3">
					<p class="text-[13px] font-medium">Locations that use these names</p>
					{#each roots as r (r.id)}
						<label class="flex items-center gap-2.5 text-[13px]">
							<Switch checked={r.rename ?? false} onCheckedChange={(v) => audio.updateRoot(r.id, { rename: v })} />
							<span class="min-w-0">
								<span class="block truncate">{r.label ?? baseName(r.path)}</span>
								<span class="block truncate font-mono text-[11px] text-muted-foreground" title={r.path}>{r.path}</span>
							</span>
						</label>
					{:else}
						<p class="text-xs text-muted-foreground">Add a location under Audiobooks first.</p>
					{/each}
					{#if roots.length}
						<p class="text-xs text-muted-foreground">
							Every scan renames the audiobooks in these locations. Leave a location off if another app, such as Libation, manages its files.
						</p>
					{/if}
				</div>
			{/if}
		</NameTemplate>
	{/if}
</div>
