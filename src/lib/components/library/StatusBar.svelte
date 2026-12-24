<script lang="ts">
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import X from "@lucide/svelte/icons/x";
	import { formatSize } from "#lib/format";
	import { phone } from "#lib/phone";
	import { platform } from "#lib/platform";
	import { audible } from "#lib/stores/audible.svelte";
	import { audio } from "#lib/stores/audio.svelte";
	import { converter } from "#lib/stores/converter.svelte";
	import { lib } from "#lib/stores/library.svelte";
	import { downloads } from "#lib/stores/downloads.svelte";
	import { updater } from "#lib/updater.svelte";
	import BookCount from "./BookCount.svelte";
	import DownloadsIndicator from "./DownloadsIndicator.svelte";

	const active = $derived(lib.busy > 0 || (lib.loading && !phone.current));
	const working = $derived(active || !!audio.job || !!audible.job || !!converter.job || downloads.visible);
</script>

{#if !phone.current || working}
	<footer class="flex h-7 shrink-0 items-center gap-3 border-t bg-sidebar px-3 text-xs text-muted-foreground" aria-live="polite">
		{#if !phone.current}
			<BookCount />
			{#if lib.selected.size}
				<span class="text-foreground tabular-nums">{lib.selected.size.toLocaleString()} selected · {formatSize(lib.selectedSize)}</span>
			{/if}
		{/if}
		<span class="ml-auto flex min-w-0 items-center gap-2 phone:ml-0">
			{#if audio.job}
				{@const p = audio.job.progress}
				<button
					type="button"
					class="flex items-center gap-1.5 rounded px-1 text-foreground tabular-nums hover:underline focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
					onclick={() => lib.openSettings("audiobooks")}
				>
					<LoaderCircle class="size-3 animate-spin" />
					Scanning audiobooks{#if p?.phase === "reading" && p.total}{" "}{p.done.toLocaleString()} of {p.total.toLocaleString()}{/if}
				</button>
			{/if}
			{#if audible.job}
				<button
					type="button"
					class="flex items-center gap-1.5 rounded px-1 text-foreground tabular-nums hover:underline focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
					onclick={() => lib.openSettings("audible")}
				>
					<LoaderCircle class="size-3 animate-spin" />
					Syncing Audible
				</button>
			{/if}
			<DownloadsIndicator />
			{#if converter.job}
				<span class="flex min-w-0 items-center gap-1.5 text-foreground tabular-nums" title={converter.job.title}>
					<LoaderCircle class="size-3 shrink-0 animate-spin" />
					<span class="truncate">{converter.label}</span>
					<button
						type="button"
						class="shrink-0 rounded p-0.5 text-muted-foreground hover:text-foreground phone:p-1.5 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none disabled:opacity-50"
						aria-label="Cancel the conversion"
						title="Cancel the conversion"
						disabled={converter.job.cancelling}
						onclick={() => converter.cancel()}
					>
						<X class="size-3" />
					</button>
				</span>
			{/if}
			{#if active}
				<span class="flex items-center gap-1.5 text-foreground">
					<LoaderCircle class="size-3 animate-spin" />
					{lib.busy > 0 ? lib.busyLabel : "Loading"}
				</span>
			{/if}
			{#if lib.info && platform.caps.switchLibrary}
				<span class="truncate" title={lib.info.path}>{lib.info.path}</span>
			{/if}
			{#if updater.current && !phone.current && !platform.caps.updater}
				<span class="shrink-0 px-1 tabular-nums">v{updater.current}</span>
			{:else if updater.current && !phone.current}
				<button
					type="button"
					class="flex shrink-0 items-center gap-1.5 rounded px-1 tabular-nums hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
					title={updater.available ? `Update to ${updater.available.version}` : "Check for updates"}
					disabled={updater.checking}
					onclick={() => updater.check(true)}
				>
					{#if updater.available}
						<span class="size-1.5 rounded-full bg-ribbon"></span>
						<span class="text-foreground">Update available</span>
					{:else}
						v{updater.current}
					{/if}
				</button>
			{/if}
		</span>
	</footer>
{/if}
