<script lang="ts">
	import Send from "@lucide/svelte/icons/send";
	import { Button } from "#lib/components/ui/button";
	import * as Dialog from "#lib/components/ui/dialog";
	import { plural } from "#lib/format";
	import { lib } from "#lib/stores/library.svelte";

	let { open = $bindable(false) }: { open: boolean } = $props();
</script>

<Dialog.Root bind:open>
	<Dialog.Content class="sm:max-w-sm">
		<Dialog.Header>
			<Dialog.Title>Send to Kindle</Dialog.Title>
			<Dialog.Description>Where should {plural(lib.selectedIds.length, "book")} go?</Dialog.Description>
		</Dialog.Header>
		<div class="grid gap-2">
			{#each lib.kindleTargets as t (t.target)}
				<Button variant="outline" class="justify-start" onclick={() => lib.sendToKindle(t.target)}>
					<Send /><span class="truncate">{t.label}</span>
				</Button>
			{/each}
		</div>
	</Dialog.Content>
</Dialog.Root>
