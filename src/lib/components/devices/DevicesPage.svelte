<script lang="ts">
	import Battery from "@lucide/svelte/icons/battery";
	import BatteryCharging from "@lucide/svelte/icons/battery-charging";
	import BatteryFull from "@lucide/svelte/icons/battery-full";
	import BatteryLow from "@lucide/svelte/icons/battery-low";
	import BatteryMedium from "@lucide/svelte/icons/battery-medium";
	import ChevronDown from "@lucide/svelte/icons/chevron-down";
	import Copy from "@lucide/svelte/icons/copy";
	import Download from "@lucide/svelte/icons/download";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import Plus from "@lucide/svelte/icons/plus";
	import RefreshCw from "@lucide/svelte/icons/refresh-cw";
	import Tablet from "@lucide/svelte/icons/tablet";
	import Trash from "@lucide/svelte/icons/trash";
	import { onMount } from "svelte";
	import { toast } from "svelte-sonner";
	import SentBooks from "#lib/components/settings/SentBooks.svelte";
	import { Badge } from "#lib/components/ui/badge";
	import { Button } from "#lib/components/ui/button";
	import { Input } from "#lib/components/ui/input";
	import { Label } from "#lib/components/ui/label";
	import { Progress } from "#lib/components/ui/progress";
	import * as Select from "#lib/components/ui/select";
	import { Switch } from "#lib/components/ui/switch";
	import { errorMessage, formatDateTime, formatSize, plural } from "#lib/format";
	import { kindle, save, type DeviceState, type KindleDevice, type KindleStatus, type NewDevice, type ReaderKind } from "#lib/kindle";
	import { cn } from "#lib/utils";
	import ReaderSettings from "./ReaderSettings.svelte";
	import ReadingStats from "./ReadingStats.svelte";

	const KINDS: { value: ReaderKind; label: string }[] = [
		{ value: "koreader", label: "KOReader" },
		{ value: "kindle", label: "Kindle sync client" }
	];

	let status = $state.raw<KindleStatus | null>(null);
	let latest = $state(0);
	let loadError = $state("");
	let error = $state("");
	let busy = $state(false);
	let loading = $state(false);

	let adding = $state(false);
	let name = $state("");
	let kind = $state<ReaderKind>("koreader");
	let created = $state.raw<NewDevice | null>(null);
	let deleting = $state<number | null>(null);
	let open = $state<number | null>(null);

	const catalog = `${location.origin}/opds`;
	const devices = $derived(status?.devices ?? []);

	onMount(() => {
		void load();
		void kindle.plugin().then(
			(found) => (latest = found.version),
			() => {}
		);
		const again = () => document.visibilityState === "visible" && void load();
		document.addEventListener("visibilitychange", again);
		return () => document.removeEventListener("visibilitychange", again);
	});

	async function load() {
		loadError = "";
		loading = true;
		try {
			status = await kindle.status();
		} catch (e) {
			loadError = errorMessage(e);
		} finally {
			loading = false;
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

	async function addDevice(e: SubmitEvent) {
		e.preventDefault();
		if (!name.trim()) return;
		await run(async () => {
			created = await kindle.addDevice(name.trim(), kind);
			name = "";
			adding = false;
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

	function when(ms: number) {
		return formatDateTime(new Date(ms).toISOString());
	}

	function batteryIcon(s: DeviceState) {
		if (s.charging) return BatteryCharging;
		const level = s.battery ?? 0;
		return level >= 80 ? BatteryFull : level >= 40 ? BatteryMedium : level >= 15 ? BatteryLow : Battery;
	}

	function used(s: DeviceState) {
		return s.free !== null && s.total ? Math.min(100, Math.max(0, ((s.total - s.free) / s.total) * 100)) : null;
	}

	function kindLabel(value: string) {
		return KINDS.find((k) => k.value === value)?.label ?? value;
	}
</script>

<div class="thin-scroll h-full overflow-y-auto">
	<div class="mx-auto w-full max-w-5xl space-y-5 p-4 sm:p-6">
		<div class="flex flex-wrap items-start gap-3">
			<div class="min-w-0 flex-1">
				<div class="flex items-center gap-2">
					<Tablet class="size-4.5 text-brand" />
					<h1 class="text-lg font-semibold">Devices</h1>
				</div>
				<p class="mt-1 max-w-2xl text-[13px] text-muted-foreground">
					E-readers that fetch books from this server over Wi-Fi. Use "Send to Kindle" on a book, or have every new book sent automatically.
				</p>
			</div>
			<Button variant="outline" size="sm" disabled={loading} onclick={load}>
				<RefreshCw class={cn(loading && "animate-spin")} />Refresh
			</Button>
			<Button size="sm" onclick={() => (adding = !adding)}><Plus />Add device</Button>
		</div>

		{#if error}
			<p class="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-[13px] text-destructive" role="alert">{error}</p>
		{/if}

		{#if loadError}
			<p class="text-[13px] text-destructive" role="alert">{loadError}</p>
		{:else if !status}
			<div class="h-32 animate-pulse rounded-lg bg-muted"></div>
		{:else}
			{#if adding || (!devices.length && !created)}
				<form class="space-y-3 rounded-lg border bg-card p-4" onsubmit={addDevice} aria-label="Add a device">
					<h2 class="text-sm font-medium">Add a device</h2>
					<p class="text-xs text-muted-foreground">
						For a jailbroken Kindle or any reader running KOReader. KOReader gets a plugin that fetches what you send as the original EPUB, syncs reading progress and highlights, and can browse the library as an OPDS catalog. The sync client is a KUAL extension for the Kindle's own reader. Each device signs in with its own token.
					</p>
					<div class="grid gap-3 sm:grid-cols-[1fr_auto_auto] sm:items-end">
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
					</div>
				</form>
			{/if}

			{#if created}
				{@const made = created}
				<div class="space-y-2 rounded-lg border border-brand/60 bg-card p-4 text-[13px]" role="status">
					<p class="font-medium">{made.name} is linked. Its token is shown only now:</p>
					<div class="flex flex-wrap items-center gap-2">
						<code class="rounded bg-muted px-2 py-1 font-mono text-sm select-all">{made.token}</code>
						<Button size="xs" variant="outline" onclick={() => copy(made.token)}><Copy />Copy</Button>
					</div>
					{#if made.kind === "kindle"}
						<p>Download the sync client, unzip it into the <code>extensions</code> folder of the Kindle once over USB, then start it from KUAL.</p>
						<Button size="sm" disabled={busy} onclick={() => download(made)}><Download />Download sync client</Button>
					{:else}
						<p>Download the plugin, unzip it into <code>koreader/plugins</code> on the device once over USB, then restart KOReader. It is under Tools › Shelfmark, and keeps itself up to date from then on.</p>
						<Button size="sm" disabled={busy} onclick={() => download(made)}><Download />Download KOReader plugin</Button>
						<p>
							To browse the whole library, add an OPDS catalog in KOReader with the address <code class="select-all">{catalog}</code>, any username and the token as the password.
						</p>
						<Button size="xs" variant="outline" onclick={() => copy(catalog)}><Copy />Copy address</Button>
					{/if}
					<div><Button size="xs" variant="ghost" onclick={() => (created = null)}>Done</Button></div>
				</div>
			{/if}

			{#if devices.length}
				<ul class="grid gap-4 lg:grid-cols-2">
					{#each devices as d (d.id)}
						{@const s = d.state}
						{@const rows = status.queue.filter((q) => q.target === d.target)}
						<li class="flex flex-col gap-3 rounded-lg border bg-card p-4">
							<div class="flex items-start gap-3">
								<span class="flex size-10 shrink-0 items-center justify-center rounded-lg bg-brand/20"><Tablet class="size-5" /></span>
								<div class="min-w-0 flex-1">
									<div class="flex flex-wrap items-center gap-2">
										<h2 class="truncate text-sm font-semibold">{d.name}</h2>
										<Badge variant="secondary">{d.kind === "kindle" ? "Kindle sync client" : "KOReader"}</Badge>
									</div>
									<p class="mt-0.5 text-xs text-muted-foreground">
										{d.lastSeen ? `Last connected ${when(d.lastSeen)}` : "Never connected"}
									</p>
								</div>
								{#if s && s.battery !== null}
									{@const Icon = batteryIcon(s)}
									<span
										class={cn("flex shrink-0 items-center gap-1 text-sm font-medium tabular-nums", s.battery < 15 && !s.charging && "text-destructive")}
										title={d.stateAt ? `${s.charging ? "Charging, " : ""}reported ${when(d.stateAt)}` : undefined}
									>
										<Icon class="size-5" />{s.battery} %
									</span>
								{/if}
								<Button size="icon-xs" variant="ghost" aria-label="Remove {d.name}" title="Remove device" disabled={busy} onclick={() => (deleting = deleting === d.id ? null : d.id)}>
									<Trash />
								</Button>
							</div>

							{#if deleting === d.id}
								<div class="flex flex-wrap items-center gap-2 rounded-md bg-destructive/10 p-2.5 text-[13px]">
									<span class="min-w-0 flex-1">Remove {d.name}? Its token stops working and its list is cleared. Books already on it stay there.</span>
									<Button size="xs" variant="ghost" onclick={() => (deleting = null)}>Cancel</Button>
									<Button size="xs" variant="destructive" onclick={() => removeDevice(d)}>Remove</Button>
								</div>
							{/if}

							{#if s}
								{@const full = used(s)}
								<dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-[13px]">
									{#if s.model}
										<dt class="text-muted-foreground">Model</dt>
										<dd class="truncate">{s.model}</dd>
									{/if}
									{#if s.koreader}
										<dt class="text-muted-foreground">KOReader</dt>
										<dd class="truncate">{s.koreader}</dd>
									{/if}
									{#if s.plugin !== null}
										<dt class="text-muted-foreground">Plugin</dt>
										<dd>
											Version {s.plugin}
											{#if latest > s.plugin}<span class="text-muted-foreground">· updates to {latest} at its next sync</span>{/if}
										</dd>
									{/if}
									{#if s.wifi}
										<dt class="text-muted-foreground">Wi-Fi</dt>
										<dd class="truncate">{s.wifi}</dd>
									{/if}
									{#if s.free !== null}
										<dt class="text-muted-foreground">Storage</dt>
										<dd>
											{formatSize(s.free)} free{#if s.total}{" "}of {formatSize(s.total)}{/if}
											{#if full !== null}<Progress value={full} class="mt-1.5 h-1.5" aria-label="Storage used" />{/if}
										</dd>
									{/if}
									<dt class="text-muted-foreground">Books</dt>
									<dd>{plural(d.books, "book")} from Shelfmark on it</dd>
								</dl>
							{:else}
								<p class="text-[13px] text-muted-foreground">
									{#if d.kind === "kindle"}
										The sync client does not report battery or storage. {plural(d.books, "book")} delivered.
									{:else}
										Battery, storage and versions show here after the device's next sync.
									{/if}
								</p>
							{/if}

							<div class="flex flex-wrap gap-x-5 gap-y-2 border-t pt-3">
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
							</div>

							{#if rows.length}
								<div class="border-t pt-2">
									<button
										type="button"
										class="flex w-full items-center gap-1.5 rounded py-1 text-left text-[13px] font-medium outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
										aria-expanded={open === d.id}
										onclick={() => (open = open === d.id ? null : d.id)}
									>
										<ChevronDown class={cn("size-4 transition-transform", open !== d.id && "-rotate-90")} />
										Sent books
										<span class="text-muted-foreground tabular-nums">{rows.length}</span>
									</button>
									{#if open === d.id}
										<SentBooks {rows} {busy} {run} />
									{/if}
								</div>
							{/if}
						</li>
					{/each}
				</ul>
			{/if}

			{#if devices.some((d) => d.kind === "koreader")}
				<ReaderSettings {devices} />
			{/if}

			<ReadingStats />
		{/if}
	</div>
</div>
