<script lang="ts" module>
	import type { DeviceSync, SyncBook } from "#lib/kindle";

	export type Tab = "syncs" | "crashes" | "plugin" | "koreader";

	const STEPS: Record<string, string> = {
		prepare: "Getting ready",
		state: "Battery and storage",
		files: "Listing the books on the device",
		progress: "Reading positions",
		highlights: "Highlights",
		statistics: "Reading times",
		reading: "Goals and finished books",
		remove: "Removing files",
		inventory: "Comparing with the server",
		receive: "Fetching books",
		notes: "Highlights from other devices",
		settings: "Reader settings",
		dictionaries: "Dictionaries",
		shelves: "Folders and collections",
		quote: "Highlight for the sleep screen",
		screens: "Pictures of the screen",
		update: "Plugin update"
	};

	const BOOKS: Record<SyncBook["what"], string> = {
		received: "Fetched",
		failed: "Could not be fetched",
		removed: "Removed",
		progress: "Reading position sent",
		highlights: "Highlights sent",
		finished: "Finished",
		rated: "Rated",
		moved: "Moved to",
		linked: "Recognized as yours"
	};

	const PROBLEM = {
		plugin: /Problem: |did not close properly|Sync: failed: /,
		koreader: / (WARN|ERROR|FATAL) |\.lua:\d+: |stack traceback|attempt to |segmentation fault|out of memory|Aborted|Killed/i
	};

	function troubles(sync: DeviceSync) {
		return sync.detail?.steps.reduce((sum, step) => sum + step.problems.length, 0) ?? 0;
	}

	export function outcome(sync: DeviceSync) {
		if (!sync.ok) return sync.error || "Sync failed";
		const parts = [
			sync.received ? `${sync.received.toLocaleString()} new` : "",
			sync.removed ? `${sync.removed.toLocaleString()} removed` : "",
			sync.failed ? `${sync.failed.toLocaleString()} failed` : ""
		].filter(Boolean);
		return parts.join(", ") || "Nothing new";
	}
</script>

<script lang="ts">
	import ChevronDown from "@lucide/svelte/icons/chevron-down";
	import Copy from "@lucide/svelte/icons/copy";
	import Download from "@lucide/svelte/icons/download";
	import { toast } from "svelte-sonner";
	import { Button } from "#lib/components/ui/button";
	import * as Dialog from "#lib/components/ui/dialog";
	import { Switch } from "#lib/components/ui/switch";
	import { errorMessage, formatDuration, formatSeconds, formatSize, formatTimestamp, plural } from "#lib/format";
	import { kindle, save, type DeviceLog, type KindleDevice, type SyncDetail } from "#lib/kindle";
	import { cn } from "#lib/utils";
	import Segments from "./Segments.svelte";

	let { device, tab: first = "syncs", onclose }: { device: KindleDevice; tab?: Tab; onclose: () => void } = $props();

	let picked = $state<Tab | null>(null);
	let syncs = $state.raw<DeviceSync[] | null>(null);
	let log = $state.raw<DeviceLog | null>(null);
	let loadError = $state("");
	let expanded = $state<number | null>(null);
	let filtered = $state(false);
	let attempt = $state(0);

	const id = $derived(device.id);
	const at = $derived(device.lastSync?.at);
	const tab = $derived(picked ?? first);
	const tabs = $derived([
		{ value: "syncs", label: "Syncs" },
		...(log?.crashes.length ? [{ value: "crashes", label: `Unexpected ends (${log.crashes.length})` }] : []),
		{ value: "plugin", label: "Step log" },
		{ value: "koreader", label: "KOReader log" }
	]);
	const listed = $derived((syncs ?? []).filter((s) => !filtered || !s.ok || s.failed > 0 || troubles(s) > 0));
	const text = $derived(tab === "plugin" || tab === "koreader" ? (log?.[tab] ?? null) : null);
	const lines = $derived.by(() => {
		if (text === null) return [];
		const problem = PROBLEM[tab === "plugin" ? "plugin" : "koreader"];
		return text
			.split("\n")
			.map((line) => ({ line, problem: problem.test(line) }))
			.filter((l) => (filtered ? l.problem : l.line !== ""));
	});

	$effect(() => {
		void at;
		void attempt;
		let stale = false;
		loadError = "";
		Promise.all([kindle.syncs(id), kindle.log(id)]).then(
			([found, logged]) => {
				if (stale) return;
				syncs = found.syncs;
				log = logged;
			},
			(e) => {
				if (!stale) loadError = errorMessage(e);
			}
		);
		return () => {
			stale = true;
		};
	});

	function facts(sync: DeviceSync, detail: SyncDetail) {
		const sum = (key: "requests" | "sent" | "received") => detail.steps.reduce((total, step) => total + step[key], 0);
		return [
			sync.manual ? "Started by hand" : "Started by itself",
			plural(sum("requests"), "request"),
			`${formatSize(sum("received"))} received`,
			`${formatSize(sum("sent"))} sent`,
			detail.battery !== null ? `battery ${detail.battery} %` : "",
			detail.plugin !== null ? `plugin ${detail.plugin}` : ""
		]
			.filter(Boolean)
			.join(" · ");
	}

	function byKind(books: SyncBook[]) {
		return (Object.keys(BOOKS) as SyncBook["what"][])
			.map((what) => ({ what, books: books.filter((b) => b.what === what) }))
			.filter((group) => group.books.length);
	}

	function note(book: SyncBook) {
		if (!book.note) return "";
		return book.what === "highlights" ? plural(Number(book.note), "highlight") : book.note;
	}

	async function copy() {
		try {
			await navigator.clipboard.writeText(lines.map((l) => l.line).join("\n"));
			toast.success("Copied");
		} catch {
			toast.error("Could not copy");
		}
	}

	function download() {
		if (text === null) return;
		const name = device.name.replace(/[^\p{L}\p{N}]+/gu, "-");
		save(new Blob([text], { type: "text/plain" }), `${name}-${tab === "plugin" ? "steps" : "koreader"}.log`);
	}
</script>

{#snippet excerpt(shown: { line: string; problem: boolean }[], label: string, className: string)}
	<div
		class={cn("thin-scroll overflow-auto rounded-md bg-muted p-2.5 font-mono text-[11px] leading-relaxed", className)}
		role="region"
		aria-label={label}
		{@attach (node) => node.scrollTo(0, node.scrollHeight)}
	>
		{#each shown as l}
			<div class={cn("break-words whitespace-pre-wrap", l.problem && "font-medium text-destructive")}>{l.line}</div>
		{/each}
	</div>
{/snippet}

{#snippet steps(detail: SyncDetail)}
	{@const longest = Math.max(1, ...detail.steps.map((s) => s.ms))}
	<ol class="space-y-1.5" aria-label="Steps">
		{#each detail.steps as step}
			<li>
				<div class="flex items-baseline gap-2">
					<span class="min-w-0 flex-1 truncate">{STEPS[step.name] ?? step.name}</span>
					<span class="text-muted-foreground tabular-nums">
						{#if step.requests}{plural(step.requests, "request")}, {formatSize(step.received + step.sent)} ·{/if}
						{formatSeconds(step.ms)}
					</span>
				</div>
				<div class="mt-0.5 h-1 rounded-full bg-muted" aria-hidden="true">
					<div class={cn("h-full min-w-0.5 rounded-full", step.problems.length ? "bg-destructive" : "bg-primary")} style:width="{(step.ms / longest) * 100}%"></div>
				</div>
				{#each step.problems as problem}
					<p class="mt-1 text-destructive [overflow-wrap:anywhere]">{problem}</p>
				{/each}
			</li>
		{/each}
	</ol>
{/snippet}

<Dialog.Root open onOpenChange={(o) => !o && onclose()}>
	<Dialog.Content class="flex h-[min(94dvh,860px)] max-w-[calc(100%-1rem)] flex-col gap-0 overflow-hidden p-0 sm:max-w-3xl">
		<header class="space-y-1 border-b py-3 pr-14 pl-4">
			<Dialog.Title class="truncate text-base font-semibold">Activity of {device.name}</Dialog.Title>
			<Dialog.Description class="text-xs text-muted-foreground">
				{log?.at ? `Logs from ${formatTimestamp(log.at)}. A new sync brings new ones.` : "What the device did at its syncs, and its logs."}
			</Dialog.Description>
		</header>

		{#if loadError}
			<div class="space-y-2 p-4">
				<p class="text-[13px] text-destructive" role="alert">{loadError}</p>
				<Button size="sm" variant="outline" onclick={() => attempt++}>Try again</Button>
			</div>
		{:else if !syncs || !log}
			<div class="space-y-2 p-4">
				{#each [1, 2, 3] as n (n)}<div class="h-10 animate-pulse rounded bg-muted"></div>{/each}
			</div>
		{:else}
			<div class="flex flex-wrap items-center gap-x-4 gap-y-2 border-b px-4 py-2">
				<Segments label="Show" value={tab} options={tabs} onchange={(v) => (picked = v as Tab)} />
				{#if tab !== "crashes"}
					<label class="flex items-center gap-2 text-xs">
						<Switch bind:checked={filtered} />
						Problems only
					</label>
				{/if}
				{#if text !== null}
					<div class="ml-auto flex gap-1.5">
						<Button size="xs" variant="outline" disabled={!lines.length} onclick={copy}><Copy />Copy</Button>
						<Button size="xs" variant="outline" onclick={download}><Download />Download</Button>
					</div>
				{/if}
			</div>

			{#if tab === "syncs"}
				<div class="thin-scroll min-h-0 flex-1 overflow-y-auto px-4 py-1">
					{#if !listed.length}
						<p class="py-3 text-[13px] text-muted-foreground">{syncs.length ? "No syncs with problems." : "No syncs on record."}</p>
					{:else}
						<ul class="divide-y text-[13px]">
							{#each listed as s (s.at)}
								{@const problems = troubles(s)}
								<li>
									<button
										type="button"
										class="flex w-full items-start gap-1.5 rounded py-2 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
										aria-expanded={expanded === s.at}
										onclick={() => (expanded = expanded === s.at ? null : s.at)}
									>
										<ChevronDown class={cn("mt-0.5 size-4 shrink-0 transition-transform", expanded !== s.at && "-rotate-90")} />
										<span class="flex min-w-0 flex-1 flex-wrap gap-x-3">
											<span class="text-muted-foreground tabular-nums">{formatTimestamp(s.at)}</span>
											<span class="min-w-0 flex-1 basis-40 [overflow-wrap:anywhere]">
												<span class={cn((!s.ok || s.failed > 0) && "text-destructive")}>{outcome(s)}</span>
												{#if s.manual}<span class="text-muted-foreground">· by hand</span>{/if}
												{#if s.ok && problems}<span class="text-destructive">· {plural(problems, "problem")}</span>{/if}
											</span>
										</span>
										{#if s.detail?.ms != null}
											<span class="text-muted-foreground tabular-nums">{formatSeconds(s.detail.ms)}</span>
										{/if}
									</button>
									{#if expanded === s.at}
										<div class="space-y-3 pb-3 pl-5.5 text-xs">
											{#if s.detail}
												<p class="text-muted-foreground">{facts(s, s.detail)}</p>
												{@render steps(s.detail)}
												{#each byKind(s.detail.books) as group (group.what)}
													<div>
														<h3 class={cn("font-medium", group.what === "failed" && "text-destructive")}>{BOOKS[group.what]}</h3>
														<ul class="text-muted-foreground">
															{#each group.books as book}
																<li class="[overflow-wrap:anywhere]">{book.title}{#if note(book)}{" "}· {note(book)}{/if}</li>
															{/each}
														</ul>
													</div>
												{/each}
											{:else}
												<p class="text-muted-foreground">This sync came without details. The plugin sends them from version 7 on.</p>
											{/if}
										</div>
									{/if}
								</li>
							{/each}
						</ul>
					{/if}
				</div>
			{:else if tab === "crashes"}
				<div class="thin-scroll min-h-0 flex-1 space-y-4 overflow-y-auto p-4 text-[13px]">
					<p class="text-xs text-muted-foreground">
						KOReader stopped without closing: it crashed, it hung and was ended, or the battery ran out. The device noticed at the next start.
					</p>
					{#each log.crashes as crash (crash.at)}
						<section class="space-y-1.5">
							<h3 class="font-medium">Last sign of life {formatTimestamp(crash.at)}</h3>
							<p class="text-xs text-muted-foreground [overflow-wrap:anywhere]">
								{#if crash.started !== null && crash.at > crash.started}Running for {formatDuration(crash.at - crash.started)}.{/if}
								{#if crash.step}The last thing noted was “{crash.step}”.{/if}
							</p>
							{#if crash.log}
								{@render excerpt(
									crash.log.split("\n").filter(Boolean).map((line) => ({ line, problem: PROBLEM.koreader.test(line) })),
									"The end of KOReader's log",
									"max-h-72"
								)}
							{/if}
						</section>
					{/each}
				</div>
			{:else}
				<div class="flex min-h-0 flex-1 flex-col gap-2 p-4">
					{#if text === null}
						<p class="text-[13px] text-muted-foreground">
							{#if !log.at}
								Shown after the device's next sync with plugin version 7 or newer. If it stays empty, check “Send logs to Shelfmark” in the plugin menu.
							{:else}
								The device has no such log.
							{/if}
						</p>
					{:else}
						{#if !lines.length}
							<p class="flex-1 text-[13px] text-muted-foreground">{filtered ? "No problems in this log." : "This log is empty."}</p>
						{:else}
							{#key `${tab} ${filtered} ${log.at}`}
								{@render excerpt(lines, tab === "plugin" ? "Step log" : "KOReader log", "min-h-0 flex-1")}
							{/key}
						{/if}
						<p class="text-xs text-muted-foreground">
							The newest lines are at the end. Titles of books and the name of the Wi-Fi can be in it. The device token and the address of this server are taken out.
						</p>
					{/if}
				</div>
			{/if}
		{/if}
	</Dialog.Content>
</Dialog.Root>
