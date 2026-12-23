<script lang="ts">
	import Mail from "@lucide/svelte/icons/mail";
	import { onMount } from "svelte";
	import { toast } from "svelte-sonner";
	import AutoSend from "#lib/components/devices/AutoSend.svelte";
	import { Button } from "#lib/components/ui/button";
	import { Input } from "#lib/components/ui/input";
	import { Label } from "#lib/components/ui/label";
	import { errorMessage } from "#lib/format";
	import { EMAIL, kindle, type KindleStatus } from "#lib/kindle";
	import { lib } from "#lib/stores/library.svelte";
	import SentBooks from "./SentBooks.svelte";

	let status = $state.raw<KindleStatus | null>(null);
	let loadError = $state("");
	let error = $state("");
	let busy = $state(false);
	let address = $state("");

	const sent = $derived(status?.queue.filter((q) => q.target === EMAIL) ?? []);

	onMount(() => void load());

	async function load() {
		loadError = "";
		try {
			status = await kindle.status();
			address = status.email?.address ?? "";
		} catch (e) {
			loadError = errorMessage(e);
		}
	}

	async function run(work: () => Promise<unknown>, done?: string) {
		if (busy) return;
		busy = true;
		error = "";
		try {
			await work();
			if (done) toast.success(done);
		} catch (e) {
			error = errorMessage(e);
		} finally {
			busy = false;
			await load();
		}
	}

	function saveEmail(e: SubmitEvent) {
		e.preventDefault();
		const next = address.trim();
		void run(() => kindle.setEmail(next || null, status?.email?.auto ?? false), next ? "Kindle address saved" : "Kindle address removed");
	}
</script>

<div class="space-y-4">
	<div class="flex items-center gap-2">
		<Mail class="size-4 text-primary" />
		<h2 class="text-sm font-semibold">Send to Kindle email</h2>
	</div>
	<p class="text-[13px] text-muted-foreground">
		Mail books to your <code>@kindle.com</code> address; Amazon delivers them to any Kindle. A jailbroken Kindle can fetch books straight from this server instead: set that up under
		<button type="button" class="font-medium text-foreground underline underline-offset-2" onclick={() => (lib.page = "devices")}>Devices</button>.
	</p>

	{#if error}
		<p class="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-[13px] text-destructive" role="alert">{error}</p>
	{/if}

	{#if loadError}
		<p class="text-[13px] text-destructive" role="alert">{loadError}</p>
		<Button size="sm" variant="outline" onclick={load}>Try again</Button>
	{/if}

	{#if !status}
		{#if !loadError}<div class="h-16 animate-pulse rounded-lg bg-muted"></div>{/if}
	{:else if !status.smtp}
		<p class="rounded-lg border bg-card p-3.5 text-[13px] text-muted-foreground">
			This server has no mail server set up. An admin sets <code>SHELFMARK_SMTP_HOST</code> and <code>SHELFMARK_SMTP_FROM</code> to turn this on.
		</p>
	{:else}
		<div class="space-y-3 rounded-lg border bg-card p-3.5">
			<form class="space-y-3" onsubmit={saveEmail} aria-label="Send to Kindle email">
				<div class="grid gap-2">
					<Label for="kindle-address">Your Kindle address</Label>
					<div class="flex flex-wrap items-center gap-2">
						<Input id="kindle-address" class="min-w-0 flex-1" type="email" autocomplete="off" placeholder="name@kindle.com" bind:value={address} />
						<Button size="sm" type="submit" disabled={busy || address.trim() === (status.email?.address ?? "")}>Save</Button>
						{#if status.email}
							<Button size="sm" type="button" variant="outline" disabled={busy} onclick={() => run(() => kindle.testEmail(), "Test document sent")}>Send a test</Button>
						{/if}
					</div>
				</div>
				<p class="text-xs text-muted-foreground">
					Amazon only accepts mail from approved senders: add <code class="select-all">{status.sender}</code> under Preferences, Personal Document Settings in your Amazon account. Books are sent as EPUB or PDF, up to 50 MB, and pass through Amazon.
				</p>
			</form>
			{#if status.email}
				<AutoSend target={EMAIL} name="email" label="Emails automatically" auto={status.email.auto} rules={status.email.rules} {busy} onchange={load} />
			{/if}
		</div>

		{#if sent.length}
			<div class="space-y-2 rounded-lg border bg-card p-3.5">
				<h3 class="text-sm font-medium">Sent by email</h3>
				<SentBooks rows={sent} {busy} {run} />
			</div>
		{/if}
	{/if}
</div>
