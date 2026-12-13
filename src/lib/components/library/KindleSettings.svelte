<script lang="ts">
	import Copy from "@lucide/svelte/icons/copy";
	import Download from "@lucide/svelte/icons/download";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import Mail from "@lucide/svelte/icons/mail";
	import RotateCw from "@lucide/svelte/icons/rotate-cw";
	import Tablet from "@lucide/svelte/icons/tablet";
	import Trash from "@lucide/svelte/icons/trash";
	import X from "@lucide/svelte/icons/x";
	import { onMount } from "svelte";
	import { toast } from "svelte-sonner";
	import { Badge } from "#lib/components/ui/badge";
	import { Button } from "#lib/components/ui/button";
	import { Input } from "#lib/components/ui/input";
	import { Label } from "#lib/components/ui/label";
	import * as Select from "#lib/components/ui/select";
	import { Switch } from "#lib/components/ui/switch";
	import { errorMessage, formatDateTime } from "#lib/format";
	import ReadingStats from "./ReadingStats.svelte";
	import { EMAIL, kindle, save, type KindleDevice, type KindleQueued, type KindleStatus, type NewDevice, type ReaderKind } from "#lib/kindle";

	const KINDS: { value: ReaderKind; label: string }[] = [
		{ value: "kindle", label: "Kindle sync client" },
		{ value: "koreader", label: "KOReader" }
	];

	let status = $state.raw<KindleStatus | null>(null);
	let loadError = $state("");
	let error = $state("");
	let busy = $state(false);

	let address = $state("");
	let name = $state("");
	let kind = $state<ReaderKind>("kindle");
	let created = $state.raw<NewDevice | null>(null);
	let deleting = $state<number | null>(null);

	const catalog = `${location.origin}/opds`;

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
		if (busy) return false;
		busy = true;
		error = "";
		try {
			await work();
			if (done) toast.success(done);
			return true;
		} catch (e) {
			error = errorMessage(e);
			return false;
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

	async function addDevice(e: SubmitEvent) {
		e.preventDefault();
		if (!name.trim()) return;
		await run(async () => {
			created = await kindle.addDevice(name.trim(), kind);
			name = "";
		});
	}

	async function download(made: NewDevice) {
		const file = made.kind === "kindle" ? "shelfmark-sync.zip" : "shelfmark.koplugin.zip";
		await run(async () => save(await kindle.client(made.token, made.kind), file));
	}

	async function copy(text: string) {
		try {
			await navigator.clipboard.writeText(text);
			toast.success("Copied");
		} catch {
			toast.error("Could not copy");
		}
	}

	function removeDevice(d: KindleDevice) {
		deleting = null;
		if (created?.id === d.id) created = null;
		void run(() => kindle.removeDevice(d.id));
	}

	function where(q: KindleQueued) {
		if (q.target === EMAIL) return "Email";
		return status?.devices.find((d) => d.target === q.target)?.name ?? "Removed device";
	}

	function kindLabel(value: string) {
		return KINDS.find((k) => k.value === value)?.label ?? value;
	}
</script>

<div class="space-y-4">
	<div class="flex items-center gap-2">
		<Tablet class="size-4 text-brand" />
		<h2 class="text-sm font-semibold">Kindle</h2>
	</div>
	<p class="text-[13px] text-muted-foreground">
		Send books to your Kindle over Wi-Fi: by email through Amazon, or straight from this server to a jailbroken Kindle. Use "Send to Kindle" on a book, or have every new book sent automatically.
	</p>

	{#if error}
		<p class="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-[13px] text-destructive" role="alert">{error}</p>
	{/if}

	{#if loadError}
		<p class="text-[13px] text-destructive" role="alert">{loadError}</p>
		<Button size="sm" variant="outline" onclick={load}>Try again</Button>
	{:else if !status}
		<div class="h-16 animate-pulse rounded-lg bg-muted"></div>
	{:else}
		<form class="space-y-3 rounded-lg border bg-card p-3.5" onsubmit={saveEmail} aria-label="Send to Kindle email">
			<div class="flex items-center gap-2">
				<Mail class="size-4 text-muted-foreground" />
				<h3 class="text-sm font-medium">Send to Kindle email</h3>
			</div>
			{#if !status.smtp}
				<p class="text-[13px] text-muted-foreground">
					This server has no mail server set up. An admin sets <code>SHELFMARK_SMTP_HOST</code> and <code>SHELFMARK_SMTP_FROM</code> to turn this on.
				</p>
			{:else}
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
				{#if status.email}
					<label class="flex items-center gap-2 text-[13px]">
						<Switch checked={status.email.auto} disabled={busy} onCheckedChange={(on) => run(() => kindle.setAuto(EMAIL, on))} />
						Email every new book automatically
					</label>
				{/if}
			{/if}
		</form>

		<div class="space-y-3 rounded-lg border bg-card p-3.5">
			<div class="flex items-center gap-2">
				<Tablet class="size-4 text-muted-foreground" />
				<h3 class="text-sm font-medium">Devices</h3>
			</div>
			<p class="text-xs text-muted-foreground">
				For a jailbroken Kindle. The sync client is a KUAL extension for the Kindle's own reader; KOReader gets a plugin that fetches what you send as the original EPUB, and can browse the library as an OPDS catalog. Each device signs in with its own token.
			</p>
			<form class="grid gap-3 sm:grid-cols-[1fr_auto_auto] sm:items-end" onsubmit={addDevice} aria-label="Add a device">
				<div class="grid gap-2">
					<Label for="device-name">Name</Label>
					<Input id="device-name" autocomplete="off" placeholder="Paperwhite" bind:value={name} />
				</div>
				<div class="grid gap-2">
					<Label>Type</Label>
					<Select.Root type="single" value={kind} onValueChange={(v) => (kind = v as ReaderKind)}>
						<Select.Trigger class="w-48" size="sm" aria-label="Type of device">
							<span class="truncate">{kindLabel(kind)}</span>
						</Select.Trigger>
						<Select.Content>
							{#each KINDS as k (k.value)}
								<Select.Item value={k.value} label={k.label}>{k.label}</Select.Item>
							{/each}
						</Select.Content>
					</Select.Root>
				</div>
				<Button type="submit" size="sm" disabled={busy || !name.trim()}>
					{#if busy}<LoaderCircle class="animate-spin" />{/if}
					Add device
				</Button>
			</form>

			{#if created}
				{@const made = created}
				<div class="space-y-2 rounded-md bg-muted p-3 text-[13px]" role="status">
					<p class="font-medium">{made.name} is linked. Its token is shown only now:</p>
					<div class="flex flex-wrap items-center gap-2">
						<code class="rounded bg-background px-2 py-1 font-mono text-sm select-all">{made.token}</code>
						<Button size="xs" variant="outline" onclick={() => copy(made.token)}><Copy />Copy</Button>
					</div>
					{#if made.kind === "kindle"}
						<p>Download the sync client, unzip it into the <code>extensions</code> folder of the Kindle once over USB, then start it from KUAL.</p>
						<Button size="sm" disabled={busy} onclick={() => download(made)}><Download />Download sync client</Button>
					{:else}
						<p>Download the plugin, unzip it into <code>koreader/plugins</code> on the device once over USB, then restart KOReader. It is under Tools › Shelfmark.</p>
						<Button size="sm" disabled={busy} onclick={() => download(made)}><Download />Download KOReader plugin</Button>
						<p>
							To browse the whole library, add an OPDS catalog in KOReader with the address <code class="select-all">{catalog}</code>, any username and the token as the password.
						</p>
						<Button size="xs" variant="outline" onclick={() => copy(catalog)}><Copy />Copy address</Button>
					{/if}
					<div><Button size="xs" variant="ghost" onclick={() => (created = null)}>Done</Button></div>
				</div>
			{/if}

			{#if status.devices.length}
				<ul class="space-y-2">
					{#each status.devices as d (d.id)}
						<li class="rounded-md border p-2.5">
							<div class="flex flex-wrap items-center gap-x-3 gap-y-2">
								<div class="min-w-0 flex-1">
									<div class="flex flex-wrap items-center gap-2">
										<span class="truncate text-sm font-medium">{d.name}</span>
										<Badge variant="secondary">{d.kind === "kindle" ? "Kindle" : "KOReader"}</Badge>
									</div>
									<p class="mt-0.5 text-xs text-muted-foreground">
										{d.lastSeen ? `Last seen ${formatDateTime(new Date(d.lastSeen).toISOString())}` : "Never connected"}
										{#if d.books}· {d.books} {d.books === 1 ? "book" : "books"} on it{/if}
									</p>
								</div>
								<label class="flex items-center gap-2 text-[13px]">
									<Switch checked={d.auto} disabled={busy} onCheckedChange={(on) => run(() => kindle.setAuto(d.target, on))} />
									Send new books
								</label>
								{#if d.kind === "koreader"}
									<label class="flex items-center gap-2 text-[13px]" title="Books marked as finished in KOReader are deleted from the device at its next sync">
										<Switch checked={d.removeFinished} disabled={busy} onCheckedChange={(on) => run(() => kindle.setRemoveFinished(d.target, on))} />
										Remove finished books
									</label>
								{/if}
								<Button size="icon-xs" variant="ghost" aria-label="Remove {d.name}" title="Remove device" disabled={busy} onclick={() => (deleting = deleting === d.id ? null : d.id)}>
									<Trash />
								</Button>
							</div>
							{#if deleting === d.id}
								<div class="mt-2.5 flex flex-wrap items-center gap-2 rounded-md bg-destructive/10 p-2.5 text-[13px]">
									<span class="min-w-0 flex-1">Remove {d.name}? Its token stops working and its list is cleared. Books already on it stay there.</span>
									<Button size="xs" variant="ghost" onclick={() => (deleting = null)}>Cancel</Button>
									<Button size="xs" variant="destructive" onclick={() => removeDevice(d)}>Remove</Button>
								</div>
							{/if}
						</li>
					{/each}
				</ul>
			{/if}
		</div>

		<ReadingStats />

		{#if status.queue.length}
			<div class="space-y-2 rounded-lg border bg-card p-3.5">
				<h3 class="text-sm font-medium">Sent books</h3>
				<ul class="divide-y">
					{#each status.queue as q (`${q.target}|${q.bookId}`)}
						<li class="flex flex-wrap items-center gap-x-3 gap-y-1 py-2 text-[13px]">
							<div class="min-w-0 flex-1">
								<p class="truncate font-medium">{q.title}</p>
								<p class="truncate text-xs text-muted-foreground">
									{where(q)} ·
									{#if q.error}<span class="text-destructive">{q.error}</span>
									{:else if q.removing}Will be removed from the device at its next sync
									{:else if q.onDevice}On the device since {formatDateTime(q.delivered ?? q.queued)}
									{:else if q.delivered}Delivered {formatDateTime(q.delivered)}
									{:else}Waiting since {formatDateTime(q.queued)}{/if}
								</p>
							</div>
							{#if q.error || q.delivered}
								<Button size="icon-xs" variant="ghost" aria-label="Send {q.title} again" title="Send again" disabled={busy} onclick={() => run(() => kindle.send([q.bookId], q.target))}>
									<RotateCw />
								</Button>
							{/if}
							{#if q.onDevice}
								{#if !q.removing}
									<Button size="icon-xs" variant="ghost" aria-label="Remove {q.title} from the device" title="Remove from the device" disabled={busy} onclick={() => run(() => kindle.removeFromDevice(q.target, q.bookId))}>
										<Trash />
									</Button>
								{/if}
							{:else}
								<Button size="icon-xs" variant="ghost" aria-label="Remove {q.title} from the list" title="Remove from the list" disabled={busy} onclick={() => run(() => kindle.remove(q.target, q.bookId))}>
									<X />
								</Button>
							{/if}
						</li>
					{/each}
				</ul>
			</div>
		{/if}
	{/if}
</div>
