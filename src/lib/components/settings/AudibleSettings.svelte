<script lang="ts">
	import Cloud from "@lucide/svelte/icons/cloud";
	import Download from "@lucide/svelte/icons/download";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import RefreshCw from "@lucide/svelte/icons/refresh-cw";
	import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
	import type { JobProgress } from "#lib/api";
	import { marketplaceName } from "#lib/audible";
	import AudibleSignIn from "#lib/components/library/AudibleSignIn.svelte";
	import { Button } from "#lib/components/ui/button";
	import { Progress } from "#lib/components/ui/progress";
	import * as Select from "#lib/components/ui/select";
	import { formatDateTime, plural } from "#lib/format";
	import { platform } from "#lib/platform";
	import { session } from "#lib/platform/session.svelte";
	import { audible } from "#lib/stores/audible.svelte";
	import { audio } from "#lib/stores/audio.svelte";
	import { downloads } from "#lib/stores/downloads.svelte";
	import { pickFile } from "#lib/stores/library.svelte";
	import { cn } from "#lib/utils";

	let { onaudiobooks }: { onaudiobooks: () => void } = $props();

	let confirming = $state(false);
	let removing = $state<string | null>(null);

	const status = $derived(audible.status);
	const detected = $derived(platform.caps.nativePickers ? status.detected : null);
	const target = $derived(downloads.target);
	const selected = $derived(target.choices.find((c) => c.rootId === target.rootId) ?? null);
	const progress = $derived(audible.job?.progress ?? null);
	const ratio = $derived(progress?.phase === "covers" && progress.total ? Math.min(100, (progress.done / progress.total) * 100) : 0);

	$effect(() => {
		void audio.status.roots;
		void downloads.loadTarget();
	});

	function marketplace(locale: string) {
		const key = locale.replace(/^pre-amazon - /, "");
		const name = marketplaceName(key);
		return locale.startsWith("pre-amazon") ? `${name} (pre-Amazon)` : name;
	}

	function phase(p: JobProgress) {
		return p.phase === "covers" ? "Fetching covers" : "Reading your Audible library";
	}

	async function chooseFile() {
		const file = await pickFile("Choose Libation's AccountsSettings.json", ["json"]);
		if (file) await audible.connect(file);
	}

	async function remove(key: string, name: string) {
		removing = null;
		await audible.removeAccount(key, name);
	}

	async function disconnect() {
		confirming = false;
		await audible.disconnect();
	}
</script>

<section class="space-y-3 rounded-lg border bg-card p-3.5" aria-label="Audible">
	<div class="flex items-center gap-2">
		<Cloud class="size-4 text-sky-600 dark:text-sky-400" />
		<h3 class="text-sm font-semibold">Audible</h3>
		{#if audible.connected}
			<span class="ml-auto text-xs text-muted-foreground tabular-nums">
				{plural(status.titles, "title")} in your Audible library · {status.notDownloaded.toLocaleString()} not downloaded
			</span>
		{/if}
	</div>

	{#if !audible.connected}
		<p class="text-[13px] text-muted-foreground">
			Sign in with your Amazon account and Shelfmark can list your Audible library and download the titles you own as M4B files.
		</p>
		<AudibleSignIn variant="default" />
		<p class="text-[13px] text-muted-foreground">
			Already use Libation? Import its sign-in instead.
			{#if !platform.caps.nativePickers}
				Upload its AccountsSettings.json file, found in Libation's settings folder on your computer. Shelfmark keeps a copy of the sign-in on the server and uses it to list your Audible library and download the titles you own as M4B files.
			{:else if detected}
				Shelfmark can use Libation's sign-in.
			{:else}
				Libation was not found on this computer. Choose its AccountsSettings.json file and Shelfmark can use its sign-in.
			{/if}
		</p>
		{#if detected}
			<p class="truncate font-mono text-[11px] text-muted-foreground" title={detected}>{detected}</p>
		{/if}
		<div class="flex flex-wrap gap-2">
			{#if detected}
				<Button size="sm" onclick={() => audible.connect()}>Connect</Button>
			{/if}
			<Button size="sm" variant={platform.caps.nativePickers ? "outline" : "default"} onclick={chooseFile}>
				{platform.caps.nativePickers ? "Choose file…" : "Upload AccountsSettings.json…"}
			</Button>
		</div>
	{:else}
		{#if status.imported}
			<p class="text-[13px] text-muted-foreground">
				The sign-in is stored in Shelfmark's own settings, so syncing and downloading work without Libation. Don't remove the accounts inside Libation before uninstalling it: that can sign this copy out too.
			</p>
		{/if}
		{#if status.source}
			<p class="truncate font-mono text-[11px] text-muted-foreground" title={status.source}>{status.source}</p>
		{/if}
		{#if status.error}
			<p class="flex items-start gap-2 rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-[13px] text-destructive">
				<TriangleAlert class="mt-0.5 size-4 shrink-0" />
				The sign-in file can no longer be read: {status.error}
			</p>
		{/if}
		{#if status.accounts.length}
			<ul class="space-y-1.5">
				{#each status.accounts as account (account.key)}
					<li class="rounded-md border px-3 py-2">
						<div class="flex items-baseline gap-2">
							<span class="min-w-0 truncate text-sm font-medium">{account.name}</span>
							{#if account.email && account.email !== account.name}
								<span class="min-w-0 truncate text-xs text-muted-foreground" title={account.email}>{account.email}</span>
							{/if}
							<span class="shrink-0 text-xs text-muted-foreground">{marketplace(account.locale)}</span>
							<Button
								class="ml-auto"
								size="xs"
								variant="ghost"
								disabled={!!audible.job}
								onclick={() => (removing = removing === account.key ? null : account.key)}
							>
								Remove
							</Button>
						</div>
						{#if removing === account.key}
							<div class="mt-1.5 flex flex-wrap items-center gap-2 rounded-md bg-destructive/10 p-2 text-[13px]">
								<span class="min-w-0 flex-1">
									Remove {account.name}? Its not-downloaded titles are removed from Shelfmark. Your downloaded audiobooks and your files are not touched.
								</span>
								<Button size="xs" variant="ghost" onclick={() => (removing = null)}>Cancel</Button>
								<Button size="xs" variant="destructive" onclick={() => remove(account.key, account.name)}>Remove</Button>
							</div>
						{/if}
						{#if account.problem}
							<p class="mt-0.5 flex items-start gap-1.5 text-xs text-muted-foreground">
								<TriangleAlert class="mt-px size-3 shrink-0" />{account.problem}
							</p>
						{/if}
					</li>
				{/each}
			</ul>
		{/if}

		<div class="space-y-2 rounded-md border px-3 py-2.5">
			<div class="flex items-center gap-2">
				<Download class="size-3.5 shrink-0 text-muted-foreground" />
				<h4 class="text-sm font-medium">Download folder</h4>
			</div>
			{#if !downloads.targetKnown}
				<div class="h-4 w-2/3 animate-pulse rounded bg-muted"></div>
			{:else if target.choices.length > 1 && session.isAdmin}
				<Select.Root type="single" value={String(target.rootId)} onValueChange={(v) => downloads.setTarget(Number(v))}>
					<Select.Trigger class="w-full" size="sm" aria-label="Download folder">
						<span class="truncate">{selected?.label ?? "Choose a folder"}</span>
					</Select.Trigger>
					<Select.Content>
						{#each target.choices as choice (choice.rootId)}
							<Select.Item value={String(choice.rootId)} label={choice.label}>
								<span class="flex min-w-0 flex-col items-start">
									<span class="text-sm">{choice.label}</span>
									<span class="font-mono text-[11px] text-muted-foreground">{choice.path}</span>
								</span>
							</Select.Item>
						{/each}
					</Select.Content>
				</Select.Root>
				{#if selected}
					<p class="truncate font-mono text-[11px] text-muted-foreground" title={selected.path}>{selected.path}</p>
				{/if}
			{:else if selected}
				<p class="truncate font-mono text-[11px] text-muted-foreground" title={selected.path}>{selected.path}</p>
			{:else if session.isAdmin}
				<p class="text-[13px] text-muted-foreground">
					Downloads need a folder to go to. In the Audiobooks section, {audio.hasLocation ? "turn on" : "add a location and turn on"} "Shelfmark may add files here" for the location you want to use.
				</p>
				<Button size="xs" variant="outline" onclick={onaudiobooks}>Go to Audiobooks</Button>
			{:else}
				<p class="text-[13px] text-muted-foreground">Downloads need a folder to go to. Ask an admin to set one up.</p>
			{/if}
			{#if downloads.targetKnown && selected && !selected.available}
				<p class="flex items-start gap-1.5 text-[13px] text-muted-foreground">
					<TriangleAlert class="mt-0.5 size-3.5 shrink-0" />
					{platform.caps.nativePickers ? "This computer" : "The server"} cannot use this folder, so downloads will fail. {session.isAdmin ? "Choose the right folder in the Audiobooks section." : "Ask an admin to choose the right folder."}
				</p>
				{#if session.isAdmin}
					<Button size="xs" variant="outline" onclick={onaudiobooks}>Go to Audiobooks</Button>
				{/if}
			{:else if downloads.targetKnown && selected}
				<p class="text-xs text-muted-foreground">Titles you download are saved here as M4B files.</p>
			{/if}
		</div>

		{#if audible.job}
			<div class="space-y-2 rounded-lg border bg-muted/40 p-3" role="status" aria-live="polite">
				<div class="flex items-center gap-2 text-[13px]">
					<LoaderCircle class="size-3.5 shrink-0 animate-spin" />
					<span class="font-medium">{progress ? phase(progress) : "Starting sync"}</span>
					{#if progress?.phase === "library"}
						<span class="text-xs text-muted-foreground tabular-nums">{plural(progress.done, "title")} so far</span>
					{:else if progress?.phase === "covers" && progress.total}
						<span class="text-xs text-muted-foreground tabular-nums">{progress.done.toLocaleString()} of {progress.total.toLocaleString()}</span>
					{/if}
					<Button class="ml-auto" size="xs" variant="outline" disabled={audible.job.cancelling} onclick={() => audible.cancel()}>
						{audible.job.cancelling ? "Cancelling" : "Cancel"}
					</Button>
				</div>
				<Progress value={ratio} class={cn(progress?.phase !== "covers" && "animate-pulse")} aria-label="Audible sync progress" />
				{#if progress?.current}
					<p class="truncate text-xs text-muted-foreground">{progress.current}</p>
				{/if}
			</div>
		{/if}

		<AudibleSignIn variant="outline" />

		<div class="flex flex-wrap items-center gap-2">
			<Button size="sm" variant="outline" disabled={!!audible.job || !!status.error} onclick={() => audible.sync()}>
				<RefreshCw />Sync now
			</Button>
			{#if detected && detected !== status.source}
				<Button
					size="sm"
					variant="ghost"
					disabled={!!audible.job}
					title={`Copy the sign-in again from ${detected}`}
					onclick={() => audible.connect()}
				>
					Import again from Libation
				</Button>
			{/if}
			<Button size="sm" variant="ghost" disabled={!!audible.job} onclick={() => (confirming = !confirming)}>Disconnect</Button>
			<span class="ml-auto text-xs text-muted-foreground">
				{status.lastSync ? `Last synced ${formatDateTime(status.lastSync)}` : "Not synced yet"}
			</span>
		</div>

		{#if confirming}
			<div class="flex flex-wrap items-center gap-2 rounded-md bg-destructive/10 p-2.5 text-[13px]">
				<span class="min-w-0 flex-1">
					Disconnect from Audible? The {plural(status.notDownloaded, "not-downloaded title")} are removed from Shelfmark. Your downloaded audiobooks and your files are not touched, and the copied sign-in stays {platform.caps.nativePickers ? "on this computer" : "on the server"} so you can reconnect.
				</span>
				<Button size="xs" variant="ghost" onclick={() => (confirming = false)}>Cancel</Button>
				<Button size="xs" variant="destructive" onclick={disconnect}>Disconnect</Button>
			</div>
		{/if}
	{/if}
</section>
