<script lang="ts">
	import { onMount } from "svelte";
	import { toast } from "svelte-sonner";
	import { api } from "#lib/api";
	import { Button } from "#lib/components/ui/button";
	import { Input } from "#lib/components/ui/input";
	import { Label } from "#lib/components/ui/label";
	import { errorMessage } from "#lib/format";
	import { openLink } from "#lib/links";
	import { platform } from "#lib/platform";

	const KEYS = "https://platform.claude.com/settings/keys";

	let ready = $state<boolean | null>(null);
	let error = $state("");
	let busy = $state(false);
	let key = $state("");

	onMount(() => void load());

	async function load() {
		try {
			ready = await api.claudeReady();
		} catch (e) {
			error = errorMessage(e);
		}
	}

	async function save(next: string | null) {
		busy = true;
		error = "";
		try {
			await api.setClaudeKey(next);
			key = "";
			toast.success(next ? "API key saved" : "API key removed");
		} catch (e) {
			error = errorMessage(e);
		} finally {
			busy = false;
			await load();
		}
	}
</script>

<div class="space-y-4">
	<h2 class="text-xl font-bold tracking-tight">PDF conversion</h2>
	<p class="text-[13px] text-muted-foreground">
		{platform.caps.accounts ? "This server converts PDFs to EPUB itself" : "PDFs are converted to EPUB on this computer"}, and no page leaves it. Small or blurred text in a scan can be read wrong. If you want, Claude by Anthropic reads those spots again while you check the EPUB.
	</p>

	{#if error}
		<p class="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-[13px] text-destructive" role="alert">{error}</p>
	{/if}

	<div class="space-y-3 rounded-2xl bg-card p-4">
		{#if ready}
			<div class="flex flex-wrap items-center gap-3">
				<div class="min-w-40 flex-1">
					<p class="text-sm font-medium">Reading with Claude is on</p>
					<p class="text-xs text-muted-foreground">Your API key is saved on {platform.caps.accounts ? "the server, and every admin can use it" : "this computer"}.</p>
				</div>
				<Button size="sm" variant="outline" disabled={busy} onclick={() => save(null)}>Remove key</Button>
			</div>
		{:else}
			<form
				class="grid gap-2"
				aria-label="Reading with Claude"
				onsubmit={(e) => {
					e.preventDefault();
					void save(key.trim());
				}}
			>
				<Label for="claude-key">API key for Claude</Label>
				<div class="flex flex-wrap items-center gap-2">
					<Input id="claude-key" class="min-w-0 flex-1" type="password" autocomplete="off" placeholder="sk-ant-…" bind:value={key} />
					<Button size="sm" type="submit" disabled={busy || !key.trim()}>Save</Button>
				</div>
			</form>
		{/if}
		<p class="text-xs text-muted-foreground">
			Choose <strong>Read with Claude</strong> while you check an EPUB. Pictures and the text of the pages with open spots are then sent to Anthropic, which may keep them for 30 days. A page costs about $0.05, billed to your key. You see the total before anything is sent. Keys are made in the
			<button type="button" class="font-medium text-foreground underline underline-offset-2" onclick={() => openLink(KEYS)}>Claude Console</button>.
		</p>
	</div>
</div>
