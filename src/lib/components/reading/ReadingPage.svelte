<script lang="ts">
	import Check from "@lucide/svelte/icons/check";
	import { onMount } from "svelte";
	import { toast } from "svelte-sonner";
	import { Input } from "#lib/components/ui/input";
	import { Progress } from "#lib/components/ui/progress";
	import { errorMessage, plural } from "#lib/format";
	import { kindle, type GoalKind, type ReadingStats } from "#lib/kindle";

	const SHOWN = 30;

	let stats = $state.raw<ReadingStats | null>(null);
	let failed = $state<string | null>(null);
	let hovered = $state<number | null>(null);
	let month = $state<number | null>(null);
	let saving = $state<GoalKind | null>(null);

	async function load() {
		try {
			stats = await kindle.stats();
			failed = null;
		} catch (e) {
			failed = errorMessage(e);
		}
	}

	onMount(load);

	function duration(seconds: number) {
		const minutes = Math.round(seconds / 60);
		if (minutes < 60) return `${minutes} min`;
		return minutes % 60 ? `${Math.floor(minutes / 60)} h ${minutes % 60} min` : `${minutes / 60} h`;
	}

	function label(date: string) {
		return new Date(`${date}T00:00:00Z`).toLocaleDateString(undefined, { day: "numeric", month: "short", timeZone: "UTC" });
	}

	function monthName(key: string, long = false) {
		return new Date(`${key}-01T00:00:00Z`).toLocaleDateString(undefined, long ? { month: "long", year: "numeric", timeZone: "UTC" } : { month: "short", timeZone: "UTC" });
	}

	const goals = $derived.by(() => {
		if (!stats) return [];
		const { goals: g, progress: p } = stats;
		const rows: { kind: GoalKind; name: string; unit: string; per: number; max: number; step: number; goal: number; done: number; text: (n: number) => string; period: string }[] = [
			{ kind: "secondsDay", name: "Time a day", unit: "min", per: 60, max: 720, step: 5, goal: g.secondsDay, done: p.today.seconds, text: duration, period: "today" },
			{ kind: "pagesDay", name: "Pages a day", unit: "pages", per: 1, max: 1000, step: 5, goal: g.pagesDay, done: p.today.pages, text: (n) => plural(n, "page"), period: "today" },
			{ kind: "daysWeek", name: "Days a week", unit: "days", per: 1, max: 7, step: 1, goal: g.daysWeek, done: p.week.days, text: (n) => plural(n, "day"), period: "this week" },
			{ kind: "secondsMonth", name: "Time a month", unit: "h", per: 3600, max: 350, step: 1, goal: g.secondsMonth, done: p.month.seconds, text: duration, period: "this month" },
			{ kind: "booksYear", name: "Books a year", unit: "books", per: 1, max: 365, step: 1, goal: g.booksYear, done: p.year.books, text: (n) => plural(n, "book"), period: "this year" }
		];
		return rows;
	});

	async function setGoal(kind: GoalKind, per: number, max: number, input: HTMLInputElement) {
		if (!stats) return;
		const typed = Math.round(Number(input.value));
		const units = Number.isFinite(typed) ? Math.min(max, Math.max(0, typed)) : 0;
		input.value = units ? String(units) : "";
		if (units * per === stats.goals[kind]) return;
		saving = kind;
		try {
			await kindle.setGoals({ [kind]: units * per });
			await load();
		} catch (e) {
			toast.error(errorMessage(e));
			input.value = stats.goals[kind] ? String(stats.goals[kind] / per) : "";
		} finally {
			saving = null;
		}
	}

	const days = $derived.by(() => {
		if (!stats) return [];
		const known = new Map(stats.days.map((d) => [d.day, d]));
		return Array.from({ length: SHOWN }, (_, i) => {
			const day = stats!.today - (SHOWN - 1 - i);
			const date = new Date(day * 86_400_000).toISOString().slice(0, 10);
			return known.get(day) ?? { day, date, seconds: 0, pages: 0, met: null };
		});
	});
	const most = $derived(Math.max(1, ...days.map((d) => d.pages)));
	const shown = $derived(hovered === null ? null : (days[hovered] ?? null));
	const daily = $derived(!!stats && (stats.goals.secondsDay > 0 || stats.goals.pagesDay > 0));
	const longestMonth = $derived(Math.max(1, ...(stats?.months ?? []).map((m) => m.seconds)));
	const shownMonth = $derived(month === null || !stats ? null : (stats.months[month] ?? null));
	const tiles = $derived.by(() => {
		if (!stats) return [];
		return [
			["Time read", duration(stats.seconds)],
			["Pages", stats.pages.toLocaleString()],
			["Current streak", plural(stats.streak, "day")],
			["Longest streak", plural(stats.longestStreak, "day")],
			...(daily ? [["Daily goal streak", plural(stats.goalStreak, "day")]] : [])
		];
	});
</script>

<div class="h-full overflow-y-auto">
	<div class="mx-auto max-w-5xl space-y-6 p-4 sm:p-6">
		<div>
			<h1 class="text-lg font-semibold">Reading</h1>
			<p class="text-[13px] text-muted-foreground">
				Reading time and finished books come from the reader in Shelfmark and, at each sync, from your KOReader devices. Goals are shared with the reading goals on the device.
			</p>
		</div>

		{#if failed}
			<p class="rounded-md bg-destructive/10 p-3 text-[13px]" role="alert">{failed}</p>
		{:else if stats}
			<section class="space-y-2" aria-labelledby="goals-title">
				<h2 id="goals-title" class="text-sm font-semibold">Goals</h2>
				<ul class="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
					{#each goals as g (g.kind)}
						{@const reached = g.goal > 0 && g.done >= g.goal}
						<li class="flex flex-col gap-2.5 rounded-lg border bg-card p-3.5">
							<div class="flex items-center justify-between gap-2">
								<label for="goal-{g.kind}" class="text-[13px] font-medium">{g.name}</label>
								<span class="flex items-center gap-1.5 text-xs text-muted-foreground">
									<Input
										id="goal-{g.kind}"
										type="number"
										inputmode="numeric"
										min="0"
										max={g.max}
										step={g.step}
										placeholder="Off"
										class="h-7 w-20 text-right tabular-nums"
										value={g.goal ? g.goal / g.per : ""}
										disabled={saving === g.kind}
										onchange={(e) => setGoal(g.kind, g.per, g.max, e.currentTarget)}
									/>
									{g.unit}
								</span>
							</div>
							{#if g.goal > 0}
								<Progress value={Math.min(g.done, g.goal)} max={g.goal} aria-label="{g.name}: {g.text(g.done)} of {g.text(g.goal)}" />
								<p class="flex items-center gap-1 text-xs text-muted-foreground tabular-nums">
									{#if reached}<Check class="size-3.5 text-foreground" aria-hidden="true" />{/if}
									<span><span class="font-medium text-foreground">{g.text(g.done)}</span> of {g.text(g.goal)} {g.period}{reached ? ", reached" : ""}</span>
								</p>
							{:else}
								<p class="text-xs text-muted-foreground tabular-nums">No goal. {g.text(g.done)} {g.period}.</p>
							{/if}
						</li>
					{/each}
				</ul>
			</section>

			{#if stats.days.length}
				<section class="space-y-3 rounded-lg border bg-card p-3.5" aria-labelledby="time-title">
					<h2 id="time-title" class="text-sm font-semibold">Reading time</h2>
					<dl class="grid grid-cols-2 gap-2 sm:grid-cols-3 lg:grid-cols-5">
						{#each tiles as [name, value] (name)}
							<div class="rounded-md bg-muted px-3 py-2">
								<dt class="text-xs text-muted-foreground">{name}</dt>
								<dd class="text-base font-semibold tabular-nums">{value}</dd>
							</div>
						{/each}
					</dl>
					<figure class="space-y-1.5">
						<figcaption class="flex items-baseline justify-between gap-2 text-xs text-muted-foreground">
							<span>Pages per day, last {SHOWN} days{daily ? "; a dot marks a day the daily goal was reached" : ""}</span>
							<span class="tabular-nums" aria-live="polite">
								{#if shown}{label(shown.date)}: {plural(shown.pages, "page")}, {duration(shown.seconds)}{shown.met ? ", goal reached" : ""}{:else}Most in a day: {most}{/if}
							</span>
						</figcaption>
						<div class="flex h-24 items-stretch border-b" role="img" aria-label="Pages read per day over the last {SHOWN} days; the table below has the numbers" onpointerleave={() => (hovered = null)}>
							{#each days as d, i (d.day)}
								<div class="flex flex-1 items-end px-px" role="presentation" onpointerenter={() => (hovered = i)} title="{label(d.date)}: {plural(d.pages, 'page')}, {duration(d.seconds)}{d.met ? ', goal reached' : ''}">
									<div class="w-full rounded-t-[4px] bg-primary transition-opacity {hovered !== null && hovered !== i ? 'opacity-40' : ''}" style:height="{d.pages ? Math.max(4, (d.pages / most) * 100) : 0}%"></div>
								</div>
							{/each}
						</div>
						{#if daily}
							<div class="flex h-1.5" aria-hidden="true">
								{#each days as d (d.day)}
									<div class="flex flex-1 justify-center">{#if d.met}<span class="size-1.5 rounded-full bg-foreground"></span>{/if}</div>
								{/each}
							</div>
						{/if}
						<div class="flex justify-between text-[11px] text-muted-foreground tabular-nums">
							<span>{label(days[0].date)}</span>
							<span>Today</span>
						</div>
					</figure>
					<figure class="space-y-1.5">
						<figcaption class="flex items-baseline justify-between gap-2 text-xs text-muted-foreground">
							<span>Time per month, last 12 months</span>
							<span class="tabular-nums" aria-live="polite">
								{#if shownMonth}{monthName(shownMonth.month, true)}: {duration(shownMonth.seconds)}, {plural(shownMonth.pages, "page")}, {plural(shownMonth.days, "day")}{:else}Longest month: {duration(longestMonth)}{/if}
							</span>
						</figcaption>
						<div class="flex h-24 items-stretch border-b" role="img" aria-label="Reading time per month over the last 12 months; the table below has the numbers" onpointerleave={() => (month = null)}>
							{#each stats.months as m, i (m.month)}
								<div class="flex flex-1 items-end px-px sm:px-1" role="presentation" onpointerenter={() => (month = i)} title="{monthName(m.month, true)}: {duration(m.seconds)}">
									<div class="w-full rounded-t-[4px] bg-primary transition-opacity {month !== null && month !== i ? 'opacity-40' : ''}" style:height="{m.seconds ? Math.max(4, (m.seconds / longestMonth) * 100) : 0}%"></div>
								</div>
							{/each}
						</div>
						<div class="flex text-[11px] text-muted-foreground" aria-hidden="true">
							{#each stats.months as m (m.month)}
								<span class="flex-1 truncate text-center">{monthName(m.month)}</span>
							{/each}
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
								<tr><th class="py-1 font-normal">Month</th><th class="py-1 text-right font-normal">Time</th><th class="py-1 text-right font-normal">Pages</th><th class="py-1 text-right font-normal">Days</th></tr>
							</thead>
							<tbody class="divide-y">
								{#each stats.months.filter((m) => m.seconds).reverse() as m (m.month)}
									<tr><td class="py-1">{monthName(m.month, true)}</td><td class="py-1 text-right tabular-nums">{duration(m.seconds)}</td><td class="py-1 text-right tabular-nums">{m.pages}</td><td class="py-1 text-right tabular-nums">{m.days}</td></tr>
								{/each}
							</tbody>
						</table>
						<table class="mt-2 w-full text-left">
							<thead class="text-xs text-muted-foreground">
								<tr><th class="py-1 font-normal">Day</th><th class="py-1 text-right font-normal">Time</th><th class="py-1 text-right font-normal">Pages</th>{#if daily}<th class="py-1 text-right font-normal">Goal</th>{/if}</tr>
							</thead>
							<tbody class="divide-y">
								{#each days.filter((d) => d.pages).reverse() as d (d.day)}
									<tr><td class="py-1">{label(d.date)}</td><td class="py-1 text-right tabular-nums">{duration(d.seconds)}</td><td class="py-1 text-right tabular-nums">{d.pages}</td>{#if daily}<td class="py-1 text-right">{d.met ? "Reached" : ""}</td>{/if}</tr>
								{/each}
							</tbody>
						</table>
					</details>
				</section>
			{:else}
				<p class="rounded-lg border border-dashed p-4 text-[13px] text-muted-foreground">No reading time yet. It appears once you read a book in Shelfmark or a KOReader device with the Shelfmark plugin has synced.</p>
			{/if}

			{#if stats.devices.length}
				<section class="space-y-2 rounded-lg border bg-card p-3.5" aria-labelledby="devices-title">
					<h2 id="devices-title" class="text-sm font-semibold">Devices</h2>
					<table class="w-full text-left text-[13px]">
						<thead class="text-xs text-muted-foreground">
							<tr><th class="py-1 font-normal">Read on</th><th class="py-1 pl-2 text-right font-normal">Last {SHOWN} days</th><th class="py-1 pl-2 text-right font-normal">Total</th><th class="py-1 pl-2 text-right font-normal">Pages</th><th class="hidden py-1 pl-2 text-right font-normal sm:table-cell">Last read</th></tr>
						</thead>
						<tbody class="divide-y">
							{#each stats.devices as d (d.device)}
								<tr><td class="max-w-0 w-2/5 truncate py-1 pr-2">{d.device ?? "Removed devices"}</td><td class="py-1 pl-2 text-right whitespace-nowrap tabular-nums">{d.recent ? duration(d.recent) : "–"}</td><td class="py-1 pl-2 text-right whitespace-nowrap tabular-nums">{duration(d.seconds)}</td><td class="py-1 pl-2 text-right tabular-nums">{d.pages.toLocaleString()}</td><td class="hidden py-1 pl-2 text-right whitespace-nowrap tabular-nums sm:table-cell">{label(d.last)}</td></tr>
							{/each}
						</tbody>
					</table>
				</section>
			{/if}

			{#if stats.years.length}
				<section class="space-y-2 rounded-lg border bg-card p-3.5" aria-labelledby="years-title">
					<h2 id="years-title" class="text-sm font-semibold">Years</h2>
					<table class="w-full text-left text-[13px]">
						<thead class="text-xs text-muted-foreground">
							<tr><th class="py-1 font-normal">Year</th><th class="py-1 text-right font-normal">Books finished</th><th class="py-1 text-right font-normal">Time</th><th class="py-1 text-right font-normal">Pages</th><th class="py-1 text-right font-normal">Days</th></tr>
						</thead>
						<tbody class="divide-y">
							{#each stats.years as y (y.year)}
								<tr><td class="py-1">{y.year || "Unknown"}</td><td class="py-1 text-right tabular-nums">{y.books}</td><td class="py-1 text-right whitespace-nowrap tabular-nums">{duration(y.seconds)}</td><td class="py-1 text-right tabular-nums">{y.pages.toLocaleString()}</td><td class="py-1 text-right tabular-nums">{y.days}</td></tr>
							{/each}
						</tbody>
					</table>
				</section>
			{/if}

			{#if stats.finished.length}
				<section class="space-y-2 rounded-lg border bg-card p-3.5" aria-labelledby="finished-title">
					<h2 id="finished-title" class="text-sm font-semibold">Finished books</h2>
					<ul class="divide-y text-[13px]">
						{#each stats.finished as b (b.bookId)}
							<li class="flex items-baseline gap-3 py-1.5">
								<span class="min-w-0 flex-1 truncate">
									{b.title ?? "A book no longer in the library"}
									{#if b.authors?.length}<span class="text-muted-foreground"> · {b.authors.join(", ")}</span>{/if}
								</span>
								<span class="shrink-0 text-xs text-muted-foreground tabular-nums">{label(b.date)} {b.date.slice(0, 4)}</span>
							</li>
						{/each}
					</ul>
				</section>
			{/if}
		{/if}
	</div>
</div>
