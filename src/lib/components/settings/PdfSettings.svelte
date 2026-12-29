<script lang="ts">
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import { onDestroy, onMount } from "svelte";
	import { toast } from "svelte-sonner";
	import { api, type VisionStatus } from "#lib/api";
	import { Button } from "#lib/components/ui/button";
	import { Input } from "#lib/components/ui/input";
	import { Label } from "#lib/components/ui/label";
	import { errorMessage } from "#lib/format";
	import { openLink } from "#lib/links";
	import { platform } from "#lib/platform";

	const KEYS = "https://platform.claude.com/settings/keys";

	let status = $state.raw<VisionStatus | null>(null);
	let error = $state("");
	let failed = $state<"page" | "claude" | "server">("page");
	let busy = $state(false);
	let claudeKey = $state("");
	let editing = $state(false);
	let url = $state("");
	let model = $state("");
	let key = $state("");
	let models = $state.raw<string[]>([]);
	let listed = "";
	let running = $state.raw<ReturnType<typeof api.connectVision> | null>(null);

	const server = $derived(status?.server ?? null);
	const newKey = $derived(key.trim() || (server?.hasKey && url.trim() === server.url ? null : ""));

	onMount(() => void load());
	onDestroy(() => running?.cancel());

	async function load() {
		try {
			status = await api.visionStatus();
		} catch (e) {
			fail("page", e);
		}
	}

	function fail(at: typeof failed, e: unknown) {
		failed = at;
		error = errorMessage(e);
	}

	async function change(at: typeof failed, work: () => Promise<string | null>) {
		busy = true;
		error = "";
		try {
			const done = await work();
			if (done) toast.success(done);
		} catch (e) {
			fail(at, e);
		} finally {
			busy = false;
			await load();
		}
	}

	const saveKey = (next: string | null) =>
		change("claude", async () => {
			await api.setClaudeKey(next);
			claudeKey = "";
			return next ? "API key saved" : "API key removed";
		});

	const connect = () =>
		change("server", async () => {
			running = api.connectVision({ url: url.trim(), model: model.trim(), key: newKey });
			try {
				const end = await running.result;
				if (end.event === "failed") throw end.message;
				if (end.event === "cancelled") return null;
			} finally {
				running = null;
			}
			editing = false;
			return "Model saved";
		});

	const remove = () =>
		change("server", async () => {
			await api.removeVision();
			return "Model removed";
		});

	function edit() {
		error = "";
		url = server?.url ?? "";
		model = server?.model ?? "";
		key = "";
		editing = true;
	}

	async function list() {
		const asked = JSON.stringify([url.trim(), newKey]);
		if (!url.trim() || asked === listed) return;
		listed = asked;
		models = [];
		error = "";
		try {
			models = await api.visionModels(url.trim(), newKey);
		} catch (e) {
			listed = "";
			fail("server", e);
		}
	}
</script>

{#snippet failure(at: typeof failed)}
	{#if error && failed === at}
		<p class="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-[13px] break-words text-destructive" role="alert">{error}</p>
	{/if}
{/snippet}

<div class="space-y-4">
	<h2 class="text-xl font-bold tracking-tight">PDF conversion</h2>
	<p class="text-[13px] text-muted-foreground">
		{platform.caps.accounts ? "This server converts PDFs to EPUB itself" : "PDFs are converted to EPUB on this computer"}, and no page leaves it. Small or blurred text in a scan can be read wrong. If you want, an AI model that can see pictures reads those spots again: choose <strong>Read again</strong> while you check an EPUB. Pictures and the text of the pages with open spots are then sent to the model you set up here.
	</p>

	{@render failure("page")}

	<section class="space-y-3 rounded-2xl bg-card p-4" aria-label="Claude">
		{#if status?.claude}
			<div class="flex flex-wrap items-center gap-3">
				<div class="min-w-40 flex-1">
					<p class="text-sm font-medium">Reading with Claude is on</p>
					<p class="text-xs text-muted-foreground">Your API key is saved on {platform.caps.accounts ? "the server, and every admin can use it" : "this computer"}.</p>
				</div>
				<Button size="sm" variant="outline" disabled={busy} onclick={() => saveKey(null)}>Remove key</Button>
			</div>
		{:else}
			<form
				class="grid gap-2"
				onsubmit={(e) => {
					e.preventDefault();
					void saveKey(claudeKey.trim());
				}}
			>
				<Label for="claude-key">API key for Claude</Label>
				<div class="flex flex-wrap items-center gap-2">
					<Input id="claude-key" class="min-w-0 flex-1" type="password" autocomplete="off" placeholder="sk-ant-…" bind:value={claudeKey} />
					<Button size="sm" type="submit" disabled={busy || !claudeKey.trim()}>Save</Button>
				</div>
			</form>
		{/if}
		{@render failure("claude")}
		<p class="text-xs text-muted-foreground">
			The pages are sent to Anthropic, which may keep them for 30 days. A page costs about $0.05, billed to your key. You see the total before anything is sent. Keys are made in the
			<button type="button" class="font-medium text-foreground underline underline-offset-2" onclick={() => openLink(KEYS)}>Claude Console</button>.
		</p>
	</section>

	<section class="space-y-3 rounded-2xl bg-card p-4" aria-label="Another model">
		{#if server && !editing}
			<div class="flex flex-wrap items-center gap-3">
				<div class="min-w-40 flex-1">
					<p class="text-sm font-medium break-words">Reading with {server.model} is on</p>
					<p class="text-xs break-words text-muted-foreground">{server.url}{server.hasKey ? ", with an API key" : ""}</p>
				</div>
				<Button size="sm" variant="outline" disabled={busy} onclick={edit}>Change</Button>
				<Button size="sm" variant="outline" disabled={busy} onclick={remove}>Remove</Button>
			</div>
		{:else}
			<form
				class="grid gap-3"
				onsubmit={(e) => {
					e.preventDefault();
					void connect();
				}}
			>
				<p class="text-sm font-medium">Another model</p>
				<div class="grid gap-1.5">
					<Label for="vision-url">Address of the server</Label>
					<Input id="vision-url" inputmode="url" autocapitalize="off" autocomplete="off" spellcheck={false} placeholder="http://localhost:11434/v1" disabled={busy} bind:value={url} />
				</div>
				<div class="grid gap-1.5">
					<Label for="vision-key">API key, if the server needs one</Label>
					<Input id="vision-key" type="password" autocomplete="off" placeholder={newKey === null ? "Unchanged" : ""} disabled={busy} bind:value={key} />
				</div>
				<div class="grid gap-1.5">
					<Label for="vision-model">Model</Label>
					<Input id="vision-model" list="vision-models" autocapitalize="off" autocomplete="off" spellcheck={false} disabled={busy} onfocus={list} bind:value={model} />
					<datalist id="vision-models">
						{#each models as name (name)}
							<option value={name}></option>
						{/each}
					</datalist>
				</div>
				<div class="flex flex-wrap items-center gap-2">
					{#if running}
						<span class="flex flex-1 items-center gap-1.5 text-xs text-muted-foreground" role="status">
							<LoaderCircle class="size-3.5 shrink-0 animate-spin" />The model is reading a test picture. This can take a few minutes the first time.
						</span>
						<Button size="sm" variant="outline" onclick={() => running?.cancel()}>Cancel</Button>
					{:else}
						<Button size="sm" type="submit" disabled={busy || !url.trim() || !model.trim()}>Save</Button>
						{#if editing}<Button size="sm" variant="outline" onclick={() => ((editing = false), (error = ""))}>Cancel</Button>{/if}
					{/if}
				</div>
			</form>
		{/if}
		{@render failure("server")}
		<p class="text-xs text-muted-foreground">
			Works with every server that offers the OpenAI API and has a model that can see pictures, such as Ollama, LM Studio, llama.cpp, vLLM, OpenRouter or OpenAI.
			{#if platform.caps.accounts}Enter the address as the server that runs Shelfmark reaches it.{/if}
			A page needs a context length of about 8,000 tokens. Ollama starts with 4,000 on most computers, so raise it in its settings.
		</p>
	</section>
</div>
