<script lang="ts">
	import ChartColumn from "@lucide/svelte/icons/chart-column";
	import { onMount } from "svelte";
	import { kindle, type ReadingStats } from "#lib/kindle";

	const SHOWN = 30;

	let stats = $state.raw<ReadingStats | null>(null);
	let hovered = $state<number | null>(null);

	onMount(async () => {
		try {
			stats = await kindle.stats();
		} catch {
			stats = null;
		}
	});

	const days = $derived.by(() => {
		if (!stats) return [];
		const known = new Map(stats.days.map((d) => [d.day, d]));
		return Array.from({ length: SHOWN }, (_, i) => {
			const day = stats!.today - (SHOWN - 1 - i);
			const date = new Date(day * 86_400_000).toISOString().slice(0, 10);
			return known.get(day) ?? { day, date, seconds: 0, pages: 0 };
		});
	});
	const most = $derived(Math.max(1, ...days.map((d) => d.pages)));
	const shown = $derived(hovered === null ? null : (days[hovered] ?? null));

	function duration(seconds: number) {
		const minutes = Math.round(seconds / 60);
		if (minutes < 60) return `${minutes} min`;
		return `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
	}

	function label(date: string) {
		return new Date(`${date}T00:00:00Z`).toLocaleDateString(undefined, { day: "numeric", month: "short", timeZone: "UTC" });
	}

	function count(n: number, one: string, many: string) {
		return `${n} ${n === 1 ? one : many}`;
	}
</script>

{#if stats && stats.days.length}
	<div class="space-y-3 rounded-lg border bg-card p-3.5">
		<div class="flex items-center gap-2">
			<ChartColumn class="size-4 text-muted-foreground" />
			<h3 class="text-sm font-medium">Reading on your devices</h3>
		</div>
		<dl class="grid grid-cols-2 gap-2 sm:grid-cols-4">
			{#each [["Time read", duration(stats.seconds)], ["Pages", String(stats.pages)], ["Current streak", count(stats.streak, "day", "days")], ["Longest streak", count(stats.longestStreak, "day", "days")]] as [name, value] (name)}
				<div class="rounded-md bg-muted px-3 py-2">
					<dt class="text-xs text-muted-foreground">{name}</dt>
					<dd class="text-base font-semibold tabular-nums">{value}</dd>
				</div>
			{/each}
		</dl>
		<figure class="space-y-1.5">
			<figcaption class="flex items-baseline justify-between gap-2 text-xs text-muted-foreground">
				<span>Pages per day, last {SHOWN} days</span>
				<span class="tabular-nums" aria-live="polite">
					{#if shown}{label(shown.date)}: {count(shown.pages, "page", "pages")}, {duration(shown.seconds)}{:else}Most in a day: {most}{/if}
				</span>
			</figcaption>
			<div class="flex h-24 items-stretch border-b" role="img" aria-label="Pages read per day over the last {SHOWN} days; the table below has the numbers" onpointerleave={() => (hovered = null)}>
				{#each days as d, i (d.day)}
					<div class="flex flex-1 items-end px-px" role="presentation" onpointerenter={() => (hovered = i)} title="{label(d.date)}: {count(d.pages, 'page', 'pages')}, {duration(d.seconds)}">
						<div class="w-full rounded-t-[4px] bg-primary transition-opacity {hovered !== null && hovered !== i ? 'opacity-40' : ''}" style:height="{d.pages ? Math.max(4, (d.pages / most) * 100) : 0}%"></div>
					</div>
				{/each}
			</div>
			<div class="flex justify-between text-[11px] text-muted-foreground tabular-nums">
				<span>{label(days[0].date)}</span>
				<span>Today</span>
			</div>
		</figure>
		<details class="text-[13px]">
			<summary class="cursor-pointer text-xs text-muted-foreground">Numbers and most-read books</summary>
			{#if stats.books.length}
				<table class="mt-2 w-full text-left">
					<thead class="text-xs text-muted-foreground">
						<tr><th class="py-1 font-normal">Book</th><th class="py-1 text-right font-normal">Time</th><th class="py-1 text-right font-normal">Pages</th></tr>
					</thead>
					<tbody class="divide-y">
						{#each stats.books as b (b.bookId)}
							<tr><td class="max-w-0 truncate py-1 pr-2">{b.title}</td><td class="py-1 text-right whitespace-nowrap tabular-nums">{duration(b.seconds)}</td><td class="py-1 text-right tabular-nums">{b.pages}</td></tr>
						{/each}
					</tbody>
				</table>
			{/if}
			<table class="mt-2 w-full text-left">
				<thead class="text-xs text-muted-foreground">
					<tr><th class="py-1 font-normal">Day</th><th class="py-1 text-right font-normal">Time</th><th class="py-1 text-right font-normal">Pages</th></tr>
				</thead>
				<tbody class="divide-y">
					{#each days.filter((d) => d.pages).reverse() as d (d.day)}
						<tr><td class="py-1">{label(d.date)}</td><td class="py-1 text-right tabular-nums">{duration(d.seconds)}</td><td class="py-1 text-right tabular-nums">{d.pages}</td></tr>
					{/each}
				</tbody>
			</table>
		</details>
	</div>
{/if}
