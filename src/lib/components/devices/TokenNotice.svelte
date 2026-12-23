<script lang="ts">
	import Copy from "@lucide/svelte/icons/copy";
	import Download from "@lucide/svelte/icons/download";
	import { toast } from "svelte-sonner";
	import { Button } from "#lib/components/ui/button";
	import type { NewDevice } from "#lib/kindle";

	let {
		made,
		renewed,
		busy,
		ondownload,
		onclose
	}: { made: NewDevice; renewed: boolean; busy: boolean; ondownload: () => void; onclose: () => void } = $props();

	const catalog = `${location.origin}/opds`;

	async function copy(text: string) {
		try {
			await navigator.clipboard.writeText(text);
			toast.success("Copied");
		} catch {
			toast.error("Could not copy");
		}
	}
</script>

<div class="space-y-2 rounded-lg border border-primary/60 bg-card p-4 text-[13px]" role="status" {@attach (node) => node.scrollIntoView({ block: "nearest" })}>
	<p class="font-medium [overflow-wrap:anywhere]">{made.name} {renewed ? "has a new token. It" : "is linked. Its token"} is shown only now:</p>
	<div class="flex flex-wrap items-center gap-2">
		<code class="rounded bg-muted px-2 py-1 font-mono text-sm break-all select-all">{made.token}</code>
		<Button size="xs" variant="outline" onclick={() => copy(made.token)}><Copy />Copy</Button>
	</div>
	{#if made.kind === "kindle"}
		<p>
			Download the sync client, unzip it into the <code>extensions</code> folder of the Kindle over USB{renewed ? ", replacing the old one" : ""}, then start it from KUAL.
			{#if renewed}Or put the token into the file <code>config</code> in its folder.{/if}
		</p>
		<Button size="sm" disabled={busy} onclick={ondownload}><Download />Download sync client</Button>
	{:else}
		<p>
			Download the plugin, unzip it into <code>koreader/plugins</code> on the device over USB{renewed ? ", replacing the old one" : ""}, then restart KOReader.
			{#if renewed}
				Or type the token in under Tools › Shelfmark › Server and device token.
			{:else}
				It is under Tools › Shelfmark, and keeps itself up to date from then on.
			{/if}
		</p>
		<Button size="sm" disabled={busy} onclick={ondownload}><Download />Download KOReader plugin</Button>
		<p>
			Browse the library under Tools › Shelfmark, or add it as an OPDS catalog in KOReader with the address <code class="break-all select-all">{catalog}</code>, any username and the token as the password.
			{#if renewed}A catalog you added before needs the new token too.{/if}
		</p>
		<Button size="xs" variant="outline" onclick={() => copy(catalog)}><Copy />Copy address</Button>
	{/if}
	<div><Button size="xs" variant="ghost" onclick={onclose}>Done</Button></div>
</div>
