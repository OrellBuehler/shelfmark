<script lang="ts">
	import Battery from "@lucide/svelte/icons/battery";
	import BatteryCharging from "@lucide/svelte/icons/battery-charging";
	import BatteryFull from "@lucide/svelte/icons/battery-full";
	import BatteryLow from "@lucide/svelte/icons/battery-low";
	import BatteryMedium from "@lucide/svelte/icons/battery-medium";
	import ChevronDown from "@lucide/svelte/icons/chevron-down";
	import Ellipsis from "@lucide/svelte/icons/ellipsis";
	import FolderOpen from "@lucide/svelte/icons/folder-open";
	import KeyRound from "@lucide/svelte/icons/key-round";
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
	import * as DropdownMenu from "#lib/components/ui/dropdown-menu";
	import { Input } from "#lib/components/ui/input";
	import { Label } from "#lib/components/ui/label";
	import { Progress } from "#lib/components/ui/progress";
	import * as Select from "#lib/components/ui/select";
	import { Switch } from "#lib/components/ui/switch";
	import { errorMessage, formatSize, formatTimestamp, plural } from "#lib/format";
	import { kindle, save, type DeviceState, type KindleDevice, type KindleStatus, type NewDevice, type ReaderKind } from "#lib/kindle";
	import { look, type DeviceLook } from "#lib/look";
	import type { Profiles } from "#lib/profiles";
	import { cn } from "#lib/utils";
	import AutoSend from "./AutoSend.svelte";
	import DeviceActivity, { type Tab } from "./DeviceActivity.svelte";
	import DeviceFiles from "./DeviceFiles.svelte";
	import DeviceName from "./DeviceName.svelte";
	import DeviceView from "./DeviceView.svelte";
	import LastSync from "./LastSync.svelte";
	import ReaderSettings from "./ReaderSettings.svelte";
	import ScreenThumb from "./ScreenThumb.svelte";
	import TokenNotice from "./TokenNotice.svelte";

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
	let created = $state.raw<{ device: NewDevice; renewed: boolean } | null>(null);
	let asking = $state<{ id: number; what: "token" | "remove" } | null>(null);
	let open = $state<number | null>(null);
	let browsing = $state<number | null>(null);
	let previewing = $state<number | null>(null);
	let watching = $state<{ id: number; tab: Tab } | null>(null);
	let looks = $state.raw<Record<number, DeviceLook | null>>({});
	let sets = $state.raw<Profiles | null>(null);

	const devices = $derived(status?.devices ?? []);
	const browsed = $derived(devices.find((d) => d.id === browsing));
	const previewed = $derived(devices.find((d) => d.id === previewing));
	const watched = $derived(devices.find((d) => d.id === watching?.id));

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
			for (const d of status.devices) if (d.kind === "koreader") void glance(d.id);
		} catch (e) {
			loadError = errorMessage(e);
		} finally {
			loading = false;
		}
	}

	async function glance(id: number) {
		try {
			const found = await look.get(id);
			looks = { ...looks, [id]: found };
		} catch {
			looks = { ...looks, [id]: looks[id] ?? null };
		}
	}

	function assignedSettings(id: number) {
		const profile = sets?.devices.find((d) => d.id === id)?.profile;
		return sets?.profiles.find((p) => p.id === profile)?.settings ?? {};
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
			created = { device: await kindle.addDevice(name.trim(), kind), renewed: false };
			name = "";
			adding = false;
		});
	}

	async function download(made: NewDevice) {
		const file = made.kind === "kindle" ? "shelfmark-sync.zip" : "shelfmark.koplugin.zip";
		await run(async () => save(await kindle.client(made.token, made.kind), file));
	}

	function removeDevice(d: KindleDevice) {
		asking = null;
		if (created?.device.id === d.id) created = null;
		void run(() => kindle.removeDevice(d.id));
	}

	function renewToken(d: KindleDevice) {
		asking = null;
		void run(async () => {
			created = { device: await kindle.newToken(d.id), renewed: true };
		});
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
			<div class="min-w-60 flex-1 phone:basis-full">
				<div class="flex items-center gap-2">
					<Tablet class="size-4.5 text-primary" />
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
		{/if}

		{#if !status}
			{#if !loadError}<div class="h-32 animate-pulse rounded-lg bg-muted"></div>{/if}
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
				{#key made.device.token}
					<TokenNotice made={made.device} renewed={made.renewed} {busy} ondownload={() => download(made.device)} onclose={() => (created = null)} />
				{/key}
			{/if}

			{#if devices.length}
				<ul class="grid grid-cols-1 gap-4 lg:grid-cols-2">
					{#each devices as d (d.id)}
						{@const s = d.state}
						{@const rows = status.queue.filter((q) => q.target === d.target)}
						<li class="flex flex-col gap-3 rounded-lg border bg-card p-4">
							<div class="flex items-start gap-3">
								<span class="flex size-10 shrink-0 items-center justify-center rounded-lg bg-soft text-soft-foreground"><Tablet class="size-5" /></span>
								<div class="min-w-0 flex-1">
									<div class="flex flex-wrap items-center gap-x-2 gap-y-1">
										<DeviceName id={d.id} name={d.name} {busy} onchange={load} />
										<Badge variant="secondary">{d.kind === "kindle" ? "Kindle sync client" : "KOReader"}</Badge>
									</div>
									<p class="mt-0.5 text-xs text-muted-foreground">
										{d.lastSeen ? `Last connected ${formatTimestamp(d.lastSeen)}` : "Never connected"}
									</p>
								</div>
								{#if s && s.battery !== null}
									{@const Icon = batteryIcon(s)}
									<span
										class={cn("flex shrink-0 items-center gap-1 text-sm font-medium tabular-nums", s.battery < 15 && !s.charging && "text-destructive")}
										title={d.stateAt ? `${s.charging ? "Charging, " : ""}reported ${formatTimestamp(d.stateAt)}` : undefined}
									>
										<Icon class="size-5" />{s.battery} %
									</span>
								{/if}
								<DropdownMenu.Root>
									<DropdownMenu.Trigger>
										{#snippet child({ props })}
											<Button {...props} size="icon-xs" variant="ghost" aria-label="More for {d.name}" title="More" disabled={busy}>
												<Ellipsis />
											</Button>
										{/snippet}
									</DropdownMenu.Trigger>
									<DropdownMenu.Content align="end" class="w-44">
										<DropdownMenu.Item onSelect={() => (asking = { id: d.id, what: "token" })}><KeyRound />New token</DropdownMenu.Item>
										<DropdownMenu.Item variant="destructive" onSelect={() => (asking = { id: d.id, what: "remove" })}><Trash />Remove device</DropdownMenu.Item>
									</DropdownMenu.Content>
								</DropdownMenu.Root>
							</div>

							{#if asking?.id === d.id}
								<div class="flex flex-wrap items-center gap-2 rounded-md bg-destructive/10 p-2.5 text-[13px]">
									<span class="min-w-0 flex-1 basis-48 [overflow-wrap:anywhere]">
										{#if asking.what === "remove"}
											Remove {d.name}? Its token stops working and its list is cleared. Books already on it stay there.
										{:else if d.kind === "kindle"}
											New token for {d.name}? The old one stops working at once: the device stops syncing until you download the sync client again or put the new token in its
											<code>config</code> file.
										{:else}
											New token for {d.name}? The old one stops working at once: the device stops syncing until you download the plugin again or type the new token in under Tools ›
											Shelfmark.
										{/if}
									</span>
									<Button size="xs" variant="ghost" onclick={() => (asking = null)}>Cancel</Button>
									{#if asking.what === "remove"}
										<Button size="xs" variant="destructive" disabled={busy} onclick={() => removeDevice(d)}>Remove</Button>
									{:else}
										<Button size="xs" variant="destructive" disabled={busy} onclick={() => renewToken(d)}>New token</Button>
									{/if}
								</div>
							{/if}

							<div class="flex items-start gap-3">
								<div class="min-w-0 flex-1">
									{#if s}
										{@const full = used(s)}
										<dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-[13px]">
											{#if s.model}
												<dt class="text-muted-foreground">Model</dt>
												<dd class="truncate">{s.model}</dd>
											{/if}
											{#if s.firmware}
												<dt class="text-muted-foreground">Firmware</dt>
												<dd class="truncate">{s.firmware}</dd>
											{/if}
											{#if s.koreader}
												<dt class="text-muted-foreground">KOReader</dt>
												<dd>
													{s.koreader}
													{#if s.started && d.stateAt && s.started < d.stateAt}
														<span class="text-muted-foreground">· running since {formatTimestamp(s.started)}</span>
													{/if}
												</dd>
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
											{#if s.memory}
												<dt class="text-muted-foreground">Memory</dt>
												<dd>
													{s.available != null ? `${formatSize(s.available)} free of ${formatSize(s.memory)}` : formatSize(s.memory)}
													{#if s.used}<span class="text-muted-foreground">· KOReader uses {formatSize(s.used)}</span>{/if}
												</dd>
											{/if}
											<dt class="text-muted-foreground">Books</dt>
											<dd>{plural(d.books, "book")} from your library on it</dd>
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
								</div>
								{#if d.kind === "koreader"}
									<ScreenThumb
										class="w-20 shrink-0 sm:w-24"
										device={d.id}
										name={d.name}
										data={looks[d.id]}
										settings={assignedSettings(d.id)}
										wallpapers={sets?.wallpapers ?? []}
										onopen={() => (previewing = d.id)}
									/>
								{/if}
							</div>

							<div class="space-y-2 border-t pt-3">
								<AutoSend target={d.target} name={d.name} auto={d.auto} rules={d.rules} allowKeep {busy} onchange={load} />
								{#if d.kind === "koreader"}
									<label class="flex items-center gap-2 text-[13px]" title="Books marked as finished in KOReader are deleted from the device at its next sync">
										<Switch checked={d.removeFinished} disabled={busy} onCheckedChange={(on) => run(() => kindle.setRemoveFinished(d.target, on))} />
										Remove finished books
									</label>
								{/if}
							</div>

							{#if d.lastSync}
								<LastSync last={d.lastSync} crash={d.lastCrash} onopen={(tab) => (watching = { id: d.id, tab })} />
							{/if}

							{#if d.kind === "koreader" && d.files != null}
								<div class="border-t pt-2">
									<button
										type="button"
										class="flex w-full items-center gap-1.5 rounded py-1 text-left text-[13px] font-medium outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
										aria-haspopup="dialog"
										onclick={() => (browsing = d.id)}
									>
										<FolderOpen class="size-4" />
										On this device
										<span class="text-muted-foreground tabular-nums">{d.files.toLocaleString()}</span>
									</button>
								</div>
							{/if}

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
				<ReaderSettings {devices} {looks} bind:data={sets} />
			{/if}
		{/if}
	</div>
</div>

{#if browsed}
	<DeviceFiles device={browsed} onclose={() => (browsing = null)} onchange={load} />
{/if}

{#if watched && watching}
	<DeviceActivity device={watched} tab={watching.tab} onclose={() => (watching = null)} />
{/if}

{#if previewed}
	<DeviceView device={previewed} onclose={() => (previewing = null)} />
{/if}
