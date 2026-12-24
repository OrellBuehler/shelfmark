<script lang="ts">
	import Copy from "@lucide/svelte/icons/copy";
	import KeyRound from "@lucide/svelte/icons/key-round";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import Plus from "@lucide/svelte/icons/plus";
	import Trash from "@lucide/svelte/icons/trash";
	import { onMount } from "svelte";
	import { toast } from "svelte-sonner";
	import { Badge } from "#lib/components/ui/badge";
	import { Button } from "#lib/components/ui/button";
	import { Checkbox } from "#lib/components/ui/checkbox";
	import { Input } from "#lib/components/ui/input";
	import { Label } from "#lib/components/ui/label";
	import * as Select from "#lib/components/ui/select";
	import { errorMessage, formatDateTime } from "#lib/format";
	import { session } from "#lib/platform/session.svelte";
	import { SCOPES, tokens, type AccessToken } from "#lib/tokens";

	const EXPIRY: { value: string; label: string }[] = [
		{ value: "", label: "Never" },
		{ value: "30", label: "In 30 days" },
		{ value: "90", label: "In 90 days" },
		{ value: "365", label: "In a year" }
	];

	let list = $state.raw<AccessToken[] | null>(null);
	let loadError = $state("");
	let error = $state("");
	let busy = $state(false);
	let adding = $state(false);
	let name = $state("");
	let chosen = $state<string[]>(["read"]);
	let days = $state("");
	let created = $state.raw<(AccessToken & { token: string }) | null>(null);
	let deleting = $state<number | null>(null);

	const address = `${location.origin}/mcp`;
	const scopes = $derived(SCOPES.filter((s) => !s.admin || session.isAdmin));
	const command = $derived(created ? `claude mcp add --transport http shelfmark ${address} --header "Authorization: Bearer ${created.token}"` : "");

	onMount(() => void load());

	async function load() {
		loadError = "";
		try {
			list = await tokens.list();
		} catch (e) {
			loadError = errorMessage(e);
		}
	}

	async function run(work: () => Promise<unknown>) {
		if (busy) return;
		busy = true;
		error = "";
		try {
			await work();
		} catch (e) {
			error = errorMessage(e);
		} finally {
			busy = false;
			await load();
		}
	}

	async function create(e: SubmitEvent) {
		e.preventDefault();
		await run(async () => {
			created = await tokens.create(name.trim(), chosen, days ? Number(days) : null);
			name = "";
			adding = false;
		});
	}

	function remove(id: number) {
		deleting = null;
		if (created?.id === id) created = null;
		void run(() => tokens.remove(id));
	}

	function toggle(id: string, on: boolean) {
		chosen = on ? [...chosen, id] : chosen.filter((s) => s !== id);
	}

	async function copy(text: string) {
		try {
			await navigator.clipboard.writeText(text);
			toast.success("Copied");
		} catch {
			toast.error("Could not copy");
		}
	}

	function when(ms: number) {
		return formatDateTime(new Date(ms).toISOString());
	}

	function label(id: string) {
		return id === "player" ? "Audiobook app" : (SCOPES.find((s) => s.id === id)?.label ?? id);
	}
</script>

<div class="space-y-4">
	<div class="flex flex-wrap items-start gap-3">
		<div class="min-w-0 flex-1 phone:basis-full">
			<div class="flex items-center gap-2">
				<KeyRound class="size-4 text-primary" />
				<h2 class="text-sm font-semibold">Access tokens</h2>
			</div>
			<p class="mt-1 text-[13px] text-muted-foreground">
				Let an AI assistant work with your library over MCP, the Model Context Protocol. Each token acts as you and can do only what you allow it. The
				address is <code class="select-all">{address}</code>.
			</p>
		</div>
		<Button size="sm" onclick={() => (adding = !adding)}><Plus />New token</Button>
	</div>

	{#if error}
		<p class="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-[13px] text-destructive" role="alert">{error}</p>
	{/if}

	{#if adding}
		<form class="space-y-4 rounded-lg border bg-card p-4" onsubmit={create} aria-label="New access token">
			<div class="grid gap-3 sm:grid-cols-[1fr_auto] sm:items-end">
				<div class="grid gap-2">
					<Label for="token-name">Name</Label>
					<Input id="token-name" autocomplete="off" placeholder="Claude on my laptop" bind:value={name} />
				</div>
				<div class="grid gap-2">
					<Label>Expires</Label>
					<Select.Root type="single" value={days} onValueChange={(v) => (days = v)}>
						<Select.Trigger class="w-40" size="sm" aria-label="Expires">
							<span class="truncate">{EXPIRY.find((o) => o.value === days)?.label}</span>
						</Select.Trigger>
						<Select.Content>
							{#each EXPIRY as o (o.value)}
								<Select.Item value={o.value} label={o.label}>{o.label}</Select.Item>
							{/each}
						</Select.Content>
					</Select.Root>
				</div>
			</div>
			<fieldset class="space-y-2">
				<legend class="text-[13px] font-medium">May</legend>
				{#each scopes as s (s.id)}
					<label class="flex items-start gap-2.5 text-[13px]">
						<Checkbox class="mt-0.5" checked={chosen.includes(s.id)} onCheckedChange={(on) => toggle(s.id, on === true)} />
						<span><span class="font-medium">{s.label}</span> <span class="text-muted-foreground">· {s.about}</span></span>
					</label>
				{/each}
				{#if !session.isAdmin}
					<p class="text-xs text-muted-foreground">A token never does more than your account: editing and deleting books need an admin account.</p>
				{/if}
			</fieldset>
			<div class="flex gap-2">
				<Button type="submit" size="sm" disabled={busy || !name.trim() || !chosen.length}>
					{#if busy}<LoaderCircle class="animate-spin" />{/if}
					Create token
				</Button>
				<Button type="button" size="sm" variant="ghost" onclick={() => (adding = false)}>Cancel</Button>
			</div>
		</form>
	{/if}

	{#if created}
		{@const made = created}
		<div class="space-y-3 rounded-lg border border-primary/60 bg-card p-4 text-[13px]" role="status">
			<p class="font-medium">{made.name} is ready. The token is shown only now:</p>
			<div class="flex flex-wrap items-center gap-2">
				<code class="rounded bg-muted px-2 py-1 font-mono text-xs break-all select-all">{made.token}</code>
				<Button size="xs" variant="outline" onclick={() => copy(made.token)}><Copy />Copy</Button>
			</div>
			<div class="space-y-1.5">
				<p class="font-medium">Claude Code</p>
				<code class="block rounded bg-muted px-2 py-1.5 font-mono text-xs break-all select-all">{command}</code>
				<Button size="xs" variant="outline" onclick={() => copy(command)}><Copy />Copy command</Button>
			</div>
			<div class="space-y-1">
				<p class="font-medium">Other assistants</p>
				<p class="text-muted-foreground">
					Add a custom connector or remote MCP server with the address <code class="select-all">{address}</code> and the request header
					<code class="select-all">Authorization: Bearer {made.token}</code>. The server has to be reachable from the assistant, so an app in the cloud
					needs this address to be public.
				</p>
			</div>
			<div><Button size="xs" variant="ghost" onclick={() => (created = null)}>Done</Button></div>
		</div>
	{/if}

	{#if loadError}
		<p class="text-[13px] text-destructive" role="alert">{loadError}</p>
	{:else if !list}
		<div class="h-16 animate-pulse rounded-lg bg-muted"></div>
	{:else if list.length}
		<ul class="divide-y rounded-lg border bg-card">
			{#each list as t (t.id)}
				<li class="flex flex-wrap items-center gap-2 px-3 py-2.5 text-[13px]">
					<div class="min-w-0 flex-1 space-y-1">
						<p class="truncate font-medium">{t.name}</p>
						<div class="flex flex-wrap gap-1">
							{#each t.scopes as s (s)}<Badge variant="secondary">{label(s)}</Badge>{/each}
						</div>
						<p class="text-xs text-muted-foreground">
							Created {when(t.created)} · {t.lastUsed ? `last used ${when(t.lastUsed)}` : "never used"}
							{#if t.expires}· {t.expires < Date.now() ? "expired" : "expires"} {when(t.expires)}{/if}
						</p>
					</div>
					{#if deleting === t.id}
						<span class="text-xs">Revoke? It stops working at once.</span>
						<Button size="xs" variant="ghost" onclick={() => (deleting = null)}>Cancel</Button>
						<Button size="xs" variant="destructive" onclick={() => remove(t.id)}>Revoke</Button>
					{:else}
						<Button size="icon-xs" variant="ghost" aria-label="Revoke {t.name}" title="Revoke" disabled={busy} onclick={() => (deleting = t.id)}>
							<Trash />
						</Button>
					{/if}
				</li>
			{/each}
		</ul>
	{:else if !adding && !created}
		<p class="text-[13px] text-muted-foreground">No tokens yet.</p>
	{/if}
</div>
