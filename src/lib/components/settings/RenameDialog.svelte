<script lang="ts">
	import CircleCheck from "@lucide/svelte/icons/circle-check";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import { untrack } from "svelte";
	import { api, type JobEnd, type JobProgress, type NameKind, type RenameSummary } from "#lib/api";
	import { Button } from "#lib/components/ui/button";
	import * as Dialog from "#lib/components/ui/dialog";
	import { Progress } from "#lib/components/ui/progress";
	import { errorMessage, plural } from "#lib/format";
	import { audio } from "#lib/stores/audio.svelte";
	import { lib } from "#lib/stores/library.svelte";

	let { open = $bindable(false), kind }: { open: boolean; kind: NameKind } = $props();

	let step = $state<"checking" | "ready" | "renaming" | "done">("checking");
	let progress = $state.raw<JobProgress | null>(null);
	let summary = $state.raw<RenameSummary | null>(null);
	let failure = $state("");
	let cancelling = $state(false);
	let running: { cancel: () => void } | null = null;

	const noun = $derived(kind === "ebooks" ? "ebook" : "audiobook");
	const working = $derived(step === "checking" || step === "renaming");
	const ratio = $derived(progress && progress.total ? Math.min(100, (progress.done / progress.total) * 100) : 0);

	$effect(() => {
		if (!open) return;
		untrack(() => start(true));
		return () => running?.cancel();
	});

	function start(check: boolean) {
		step = check ? "checking" : "renaming";
		progress = null;
		summary = null;
		failure = "";
		cancelling = false;
		const job = api.renameFiles(kind, check, (p) => {
			if (running === job) progress = p;
		});
		running = job;
		const finish = (end: JobEnd<RenameSummary>) => {
			if (!check) void (kind === "ebooks" ? lib.reload() : audio.refresh());
			if (running !== job) return;
			running = null;
			if (end.event === "cancelled" && check) open = false;
			if (end.event === "done") summary = end.result;
			else failure = end.event === "failed" ? end.message : "Cancelled. Nothing was renamed.";
			step = check && !failure ? "ready" : "done";
		};
		job.result.then(finish, (e) => finish({ event: "failed", message: errorMessage(e) }));
	}

	function cancel() {
		cancelling = true;
		running?.cancel();
	}

	function headline(s: RenameSummary) {
		if (step === "done") return s.cancelled ? `Cancelled after ${plural(s.renamed, noun)}` : `Renamed ${plural(s.renamed, noun)}`;
		return s.renamed ? `${plural(s.renamed, noun)} of ${s.total.toLocaleString()} will be renamed` : `All names already follow the template`;
	}
</script>

<Dialog.Root bind:open>
	<Dialog.Content
		class="flex max-h-[min(90dvh,780px)] flex-col gap-0 overflow-hidden p-0 sm:max-w-2xl"
		showCloseButton={!working}
		interactOutsideBehavior={working ? "ignore" : "close"}
		escapeKeydownBehavior={working ? "ignore" : "close"}
	>
		<header class="border-b py-3.5 pr-14 pl-6">
			<Dialog.Title>Rename existing {noun} files</Dialog.Title>
			<Dialog.Description class="mt-0.5 text-xs text-muted-foreground">
				{kind === "ebooks" ? "Close calibre first if it has this library open." : "Covers and other files that belong to an audiobook move with it."}
			</Dialog.Description>
		</header>

		{#if working}
			<div class="space-y-3 p-6" role="status" aria-live="polite">
				<div class="flex items-center gap-2 text-sm">
					<LoaderCircle class="size-4 shrink-0 animate-spin" />
					<span class="font-medium">{step === "checking" ? "Checking names" : "Renaming files"}</span>
					{#if progress?.total}
						<span class="ml-auto text-xs text-muted-foreground tabular-nums">{progress.done.toLocaleString()} of {progress.total.toLocaleString()}</span>
					{/if}
				</div>
				<Progress value={ratio} aria-label="Progress" />
				<p class="h-4 truncate text-xs text-muted-foreground">{progress?.current ?? ""}</p>
			</div>
			<footer class="flex justify-end border-t px-6 py-3">
				<Button variant="outline" disabled={cancelling} onclick={cancel}>{cancelling ? "Cancelling" : "Cancel"}</Button>
			</footer>
		{:else}
			<div class="thin-scroll min-h-0 flex-1 space-y-4 overflow-y-auto p-6">
				{#if failure}
					<p class="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-[13px] break-words text-destructive" role="alert">{failure}</p>
				{:else if summary}
					<p class="flex items-center gap-2 text-sm font-medium">
						{#if step === "done" || !summary.renamed}<CircleCheck class="size-4 shrink-0 text-primary" />{/if}
						{headline(summary)}
					</p>
					{#if step === "ready" && summary.files.length}
						<ul class="space-y-1.5">
							{#each summary.files as file, i (i)}
								<li class="rounded-md bg-muted/60 px-2.5 py-1.5 font-mono text-[11px] break-words">
									<span class="block text-muted-foreground">{file.from}</span>
									<span class="block">{file.to}</span>
								</li>
							{/each}
						</ul>
						{#if summary.renamed > summary.files.length}
							<p class="text-xs text-muted-foreground">and {(summary.renamed - summary.files.length).toLocaleString()} more</p>
						{/if}
					{/if}
					{#if summary.skipped}
						<section class="space-y-1.5">
							<h3 class="text-[13px] font-medium">{plural(summary.skipped, noun)} {step === "ready" ? "will keep" : "kept"} the old name</h3>
							<ul class="space-y-1.5">
								{#each summary.problems as p, i (i)}
									<li class="rounded-md border px-2.5 py-1.5 text-xs break-words">
										<span class="font-medium">{p.title}</span>
										<span class="text-muted-foreground"> · {p.message}</span>
										<span class="block font-mono text-[11px] text-muted-foreground">{p.path}</span>
									</li>
								{/each}
							</ul>
						</section>
					{/if}
				{/if}
			</div>
			<footer class="flex justify-end gap-2 border-t px-6 py-3">
				{#if step === "ready" && summary?.renamed}
					<Button variant="ghost" onclick={() => (open = false)}>Cancel</Button>
					<Button onclick={() => start(false)}>Rename {plural(summary.renamed, noun)}</Button>
				{:else}
					<Button onclick={() => (open = false)}>Close</Button>
				{/if}
			</footer>
		{/if}
	</Dialog.Content>
</Dialog.Root>
