<script lang="ts">
	import CircleArrowUp from "@lucide/svelte/icons/circle-arrow-up";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import X from "@lucide/svelte/icons/x";
	import { Button } from "#lib/components/ui/button";
	import { Progress } from "#lib/components/ui/progress";
	import { phone } from "#lib/phone";
	import { audible } from "#lib/stores/audible.svelte";
	import { audio } from "#lib/stores/audio.svelte";
	import { converter } from "#lib/stores/converter.svelte";
	import { downloads } from "#lib/stores/downloads.svelte";
	import { imports } from "#lib/stores/imports.svelte";
	import { lib } from "#lib/stores/library.svelte";
	import { updater } from "#lib/updater.svelte";
	import { cn } from "#lib/utils";
	import DownloadsIndicator from "./DownloadsIndicator.svelte";
	import IconButton from "./IconButton.svelte";

	interface Task {
		label: string;
		done?: number;
		total?: number;
		count?: string;
		title?: string;
		onclick?: () => void;
		cancel?: () => void;
		stopping?: boolean;
	}

	const rail = $derived(!phone.current && !lib.sidebarOpen);
	const tasks = $derived.by(() => {
		const out: Task[] = [];
		if (audio.job) {
			const p = audio.job.progress;
			out.push({ label: "Scanning audiobooks", ...(p?.phase === "reading" && p), onclick: () => lib.openSettings("audiobooks") });
		}
		if (audible.job) out.push({ label: "Syncing Audible", onclick: () => lib.openSettings("audible") });
		if (converter.job) {
			const { title, progress: p } = converter.job;
			const { done, total } = p ?? { done: 0, total: 0 };
			const count = p?.phase === "reading" ? `${Math.min(done + 1, total)} of ${total}` : "";
			out.push({ label: converter.label, done, total, count, title, cancel: () => converter.cancel(), stopping: converter.job.cancelling });
		}
		for (const task of imports.tasks) {
			const part = task.uploaded ?? (task.progress?.total ? task.progress.done / task.progress.total : 0);
			out.push({
				label: imports.label(task),
				done: part,
				total: 1,
				count: part ? `${Math.floor(part * 100)}%` : "",
				title: task.title,
				cancel: task.cancel,
				stopping: task.cancelling
			});
		}
		if (lib.busy > 0) out.push({ label: lib.busyLabel });
		return out;
	});
	const update = $derived(phone.current ? null : updater.available);
</script>

{#snippet icon(task: Task | null)}
	{#if task}<LoaderCircle class="size-3.5 shrink-0 animate-spin text-muted-foreground" />{:else}<CircleArrowUp class="size-3.5 shrink-0 text-primary" />{/if}
{/snippet}

{#snippet line(t: Task, count: string)}
	<span class="flex items-center gap-2">
		{@render icon(t)}
		<span class="min-w-0 flex-1 truncate font-medium">{t.label}</span>
		<span class="shrink-0 text-xs text-muted-foreground tabular-nums">{count}</span>
		{#if t.cancel}
			<Button
				size="icon-xs"
				variant="ghost"
				class="-my-1 -mr-1 text-muted-foreground phone:size-8"
				aria-label="Cancel"
				title="Cancel"
				disabled={t.stopping}
				onclick={t.cancel}
			>
				<X />
			</Button>
		{/if}
	</span>
	{#if t.total && !phone.current}<Progress value={((t.done ?? 0) / t.total) * 100} class="mt-2 mb-1" aria-label={t.label} />{/if}
{/snippet}

{#if tasks.length || downloads.visible || update}
	<div
		class={cn(
			"flex shrink-0",
			rail
				? "flex-col items-center"
				: phone.current
					? "h-9 items-center gap-3 overflow-hidden border-t bg-sidebar px-3 text-xs"
					: "flex-col gap-0.5 rounded-xl border bg-background p-1 text-[13px]"
		)}
		role="status"
	>
		{#each tasks as t (`${t.label} ${t.title ?? ""}`)}
			{@const count = t.count ?? (t.total ? `${(t.done ?? 0).toLocaleString()} of ${t.total.toLocaleString()}` : "")}
			{#if rail}
				<IconButton label={count ? `${t.label}, ${count}` : t.label} side="right" size="icon-lg" onclick={t.cancel ? () => (lib.sidebarOpen = true) : t.onclick}>{@render icon(t)}</IconButton>
			{:else if t.cancel}
				<div class="min-w-0 px-2 py-1.5 phone:px-1" title={t.title}>{@render line(t, count)}</div>
			{:else}
				<button
					type="button"
					disabled={!t.onclick}
					class="min-w-0 rounded-lg px-2 py-1.5 text-left outline-none enabled:hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring phone:px-1"
					onclick={t.onclick}
				>
					{@render line(t, count)}
				</button>
			{/if}
		{/each}
		<DownloadsIndicator {rail} />
		{#if update}
			{#if rail}
				<IconButton label="Update to {update.version}" side="right" size="icon-lg" onclick={() => updater.check(true)}>{@render icon(null)}</IconButton>
			{:else}
				<button
					type="button"
					class="flex items-center gap-2 rounded-lg px-2 py-1.5 text-left font-medium outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
					onclick={() => updater.check(true)}
				>
					{@render icon(null)}
					<span class="min-w-0 flex-1 truncate">Update to {update.version}</span>
				</button>
			{/if}
		{/if}
	</div>
{/if}
