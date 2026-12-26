<script lang="ts">
	import Check from "@lucide/svelte/icons/check";
	import { onMount } from "svelte";
	import { toast } from "svelte-sonner";
	import Cover from "#lib/components/library/Cover.svelte";
	import { Button } from "#lib/components/ui/button";
	import { Input } from "#lib/components/ui/input";
	import { errorMessage, plural } from "#lib/format";
	import { kindle, type GoalKind, type ReadingStats } from "#lib/kindle";
	import { cn } from "#lib/utils";

	const SHOWN = 30;
	const RING = 2 * Math.PI * 42;

	let stats = $state.raw<ReadingStats | null>(null);
	let failed = $state<string | null>(null);
	let hovered = $state<number | null>(null);
	let month = $state<number | null>(null);
	let saving = $state<GoalKind | null>(null);
	let editing = $state(false);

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

	function total(time: { seconds: number; listened: number }) {
		return time.seconds + time.listened;
	}

	function spent(time: { seconds: number; listened: number }) {
		if (!time.listened) return duration(time.seconds);
		return `${time.seconds ? `${duration(time.seconds)} read, ` : ""}${duration(time.listened)} listened`;
	}

	function label(date: string, year = false) {
		return new Date(`${date}T00:00:00Z`).toLocaleDateString(undefined, { day: "numeric", month: "short", year: year ? "numeric" : undefined, timeZone: "UTC" });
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
			return known.get(day) ?? { day, date, seconds: 0, pages: 0, listened: 0, met: null };
		});
	});
	const most = $derived(Math.max(0, ...days.map((d) => d.pages)));
	const shown = $derived(hovered === null ? null : (days[hovered] ?? null));
	const daily = $derived(!!stats && (stats.goals.secondsDay > 0 || stats.goals.pagesDay > 0));
	const listens = $derived(!!stats?.listened);
	const longestMonth = $derived((stats?.months ?? []).reduce((a, m) => (total(m) > (a ? total(a) : 0) ? m : a), null as ReadingStats["months"][number] | null));
	const shownMonth = $derived(month === null || !stats ? null : (stats.months[month] ?? null));
	const tiles = $derived.by(() => {
		if (!stats) return [];
		return [
			["Time read", duration(stats.seconds)],
			...(listens ? [["Time listened", duration(stats.listened)]] : []),
			["Pages", stats.pages.toLocaleString()],
			["Current streak", plural(stats.streak, "day")],
			["Longest streak", plural(stats.longestStreak, "day")],
			...(daily ? [["Daily goal streak", plural(stats.goalStreak, "day")]] : [])
		];
	});

	function cover(b: ReadingStats["finished"][number]) {
		const audio = b.bookId < 0;
		return {
			id: b.bookId,
			title: b.title ?? "A book no longer in the library",
			authors: b.authors ?? [],
			lastModified: String(stats?.today),
			hasCover: b.title !== null,
			kind: audio ? ("audiobook" as const) : ("ebook" as const),
			audiobookId: audio ? -b.bookId : null,
			pairedBookId: null,
			audio: null
		};
	}
</script>

<div class="thin-scroll h-full overflow-y-auto">
	<div class="mx-auto max-w-6xl space-y-8 p-4 sm:p-8">
		<div class="flex flex-wrap items-start gap-3">
			<div class="min-w-60 flex-1">
				<h1 class="text-2xl font-bold tracking-tight">Reading</h1>
				<p class="mt-1 max-w-2xl text-[13px] text-muted-foreground">
					Reading time and finished books come from the reader in Shelfmark and, at each sync, from your KOReader devices. Listening to audiobooks counts towards your streak and time goals. Goals are shared with the reading goals on the device.
				</p>
			</div>
			{#if stats}
				<Button variant={editing ? "default" : "secondary"} class="rounded-lg px-3.5" aria-expanded={editing} onclick={() => (editing = !editing)}>
					{editing ? "Done" : "Edit goals"}
				</Button>
			{/if}
		</div>

		{#if failed}
			<p class="rounded-lg bg-destructive/10 p-3 text-[13px]" role="alert">{failed}</p>
		{:else if stats}
			<section aria-label="Goals">
				{#if editing}
					<ul class="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
						{#each goals as g (g.kind)}
							<li class="flex items-center gap-3 rounded-xl bg-card p-4">
								<div class="min-w-0 flex-1">
									<label for="goal-{g.kind}" class="block text-sm font-medium">{g.name}</label>
									<p class="mt-0.5 text-xs text-muted-foreground tabular-nums">{g.text(g.done)} {g.period}</p>
								</div>
								<Input
									id="goal-{g.kind}"
									type="number"
									inputmode="numeric"
									min="0"
									max={g.max}
									step={g.step}
									placeholder="Off"
									class="w-20 bg-background text-right tabular-nums"
									value={g.goal ? g.goal / g.per : ""}
									disabled={saving === g.kind}
									onchange={(e) => setGoal(g.kind, g.per, g.max, e.currentTarget)}
								/>
								<span class="w-10 text-[13px] text-muted-foreground">{g.unit}</span>
							</li>
						{/each}
					</ul>
				{:else if goals.some((g) => g.goal > 0)}
					<ul class="grid grid-cols-[repeat(auto-fit,minmax(min(14rem,100%),1fr))] gap-3">
						{#each goals.filter((g) => g.goal > 0) as g (g.kind)}
							{@const reached = g.done >= g.goal}
							<li class="flex items-center gap-4 rounded-2xl bg-card p-4">
								<div class="relative size-20 shrink-0">
									<svg viewBox="0 0 100 100" class="size-full -rotate-90" aria-hidden="true">
										<circle cx="50" cy="50" r="42" fill="none" stroke-width="11" class="stroke-foreground/15" />
										{#if g.done}
											<circle
												cx="50"
												cy="50"
												r="42"
												fill="none"
												stroke-width="11"
												stroke-linecap="round"
												stroke-dasharray="{RING * Math.min(1, g.done / g.goal)} {RING}"
												class="stroke-primary"
											/>
										{/if}
									</svg>
									{#if reached}<Check class="absolute inset-0 m-auto size-7 text-primary" aria-hidden="true" />{/if}
								</div>
								<div class="min-w-0">
									<p class="text-[13px] text-muted-foreground first-letter:uppercase">{g.period}</p>
									<p class="text-xl leading-tight font-bold tabular-nums">{g.text(g.done)}</p>
									<p class="mt-0.5 text-[13px] text-muted-foreground tabular-nums">of {g.text(g.goal)}{reached ? ", reached" : ""}</p>
								</div>
							</li>
						{/each}
					</ul>
				{:else}
					<p class="rounded-xl border border-dashed p-4 text-[13px] text-muted-foreground">No goals yet. Set a time, pages, days or books with "Edit goals".</p>
				{/if}
			</section>

			{#if stats.days.length}
				<dl class="grid grid-cols-[repeat(auto-fit,minmax(8.5rem,1fr))] gap-x-6 gap-y-4 border-y py-5" aria-label="Totals">
					{#each tiles as [name, value] (name)}
						<div class="flex flex-col-reverse">
							<dt class="text-[13px] text-muted-foreground">{name}</dt>
							<dd class="text-2xl leading-tight font-bold tracking-tight tabular-nums">{value}</dd>
						</div>
					{/each}
				</dl>

				<div class="grid gap-x-10 gap-y-8 lg:grid-cols-2">
					<figure class="min-w-0">
						<figcaption>
							<h2 class="text-base font-semibold">Pages per day</h2>
							<p class="mt-0.5 text-[13px] text-muted-foreground tabular-nums" aria-live="polite">
								{#if shown}
									{label(shown.date)}: {plural(shown.pages, "page")}, {spent(shown)}{shown.met ? ", goal reached" : ""}
								{:else if !most}
									No pages in the last {SHOWN} days
								{:else}
									Most in a day: {most}{daily ? ". Full color: goal reached." : ""}
								{/if}
							</p>
						</figcaption>
						<div class="mt-4 flex h-36 items-stretch border-b" role="img" aria-label="Pages read per day over the last {SHOWN} days; the tables below have the numbers" onpointerleave={() => (hovered = null)}>
							{#each days as d, i (d.day)}
								<div class="flex flex-1 items-end justify-center px-px" role="presentation" onpointerenter={() => (hovered = i)} title="{label(d.date)}: {plural(d.pages, 'page')}, {spent(d)}{d.met ? ', goal reached' : ''}">
									<div
										class={cn("w-full max-w-6 rounded-t-[4px] transition-opacity", daily && !d.met ? "bg-primary/45" : "bg-primary", hovered !== null && hovered !== i && "opacity-50")}
										style:height="{d.pages ? Math.max(4, (d.pages / most) * 100) : 0}%"
									></div>
								</div>
							{/each}
						</div>
						<div class="mt-1.5 flex justify-between text-xs text-muted-foreground tabular-nums">
							<span>{label(days[0].date)}</span>
							<span>Today</span>
						</div>
					</figure>
					<figure class="min-w-0">
						<figcaption>
							<div class="flex flex-wrap items-center gap-x-4">
								<h2 class="text-base font-semibold">Hours per month</h2>
								{#if listens}
									<ul class="flex gap-3 text-xs text-muted-foreground" aria-label="Legend">
										<li class="flex items-center gap-1.5"><span class="size-2.5 rounded-[2px] bg-primary"></span>Read</li>
										<li class="flex items-center gap-1.5"><span class="listened size-2.5 rounded-[2px]"></span>Listened</li>
									</ul>
								{/if}
							</div>
							<p class="mt-0.5 text-[13px] text-muted-foreground tabular-nums" aria-live="polite">
								{#if shownMonth}
									{monthName(shownMonth.month, true)}: {spent(shownMonth)}, {plural(shownMonth.pages, "page")}, {plural(shownMonth.days, "day")}
								{:else if longestMonth}
									Most in {monthName(longestMonth.month, true)}: {duration(total(longestMonth))}
								{:else}
									Nothing in the last 12 months
								{/if}
							</p>
						</figcaption>
						<div class="mt-4 flex h-36 items-stretch border-b" role="img" aria-label="{listens ? 'Reading and listening' : 'Reading'} time per month over the last 12 months; the tables below have the numbers" onpointerleave={() => (month = null)}>
							{#each stats.months as m, i (m.month)}
								<div class="flex flex-1 items-end justify-center px-px sm:px-1" role="presentation" onpointerenter={() => (month = i)} title="{monthName(m.month, true)}: {spent(m)}">
									<div
										class={cn("flex w-full max-w-6 flex-col gap-0.5 overflow-hidden rounded-t-[4px] transition-opacity", month !== null && month !== i && "opacity-50")}
										style:height="{longestMonth && total(m) ? Math.max(4, (total(m) / total(longestMonth)) * 100) : 0}%"
									>
										{#if m.listened}<div class="listened min-h-0.5" style:flex="{m.listened} 0 0"></div>{/if}
										{#if m.seconds}<div class="min-h-0.5 bg-primary" style:flex="{m.seconds} 0 0"></div>{/if}
									</div>
								</div>
							{/each}
						</div>
						<div class="mt-1.5 flex text-xs text-muted-foreground" aria-hidden="true">
							{#each stats.months as m (m.month)}
								<span class="flex-1 truncate text-center">{monthName(m.month)}</span>
							{/each}
						</div>
					</figure>
				</div>
			{:else}
				<p class="rounded-xl border border-dashed p-4 text-[13px] text-muted-foreground">No reading time yet. It appears once you read or listen to a book in Shelfmark or a KOReader device with the Shelfmark plugin has synced.</p>
			{/if}

			{#if stats.finished.length}
				<section aria-labelledby="finished-title">
					<h2 id="finished-title" class="text-base font-semibold">Finished books</h2>
					<ul class="mt-3.5 grid grid-cols-[repeat(auto-fill,minmax(6.5rem,1fr))] gap-x-4 gap-y-5">
						{#each stats.finished as b (b.bookId)}
							{@const book = cover(b)}
							<li class="min-w-0">
								<div class="rounded-lg shadow-md"><Cover {book} width={240} class="rounded-lg" /></div>
								<p class="mt-2 truncate text-[13px] leading-tight font-medium" title={book.title}>{book.title}</p>
								{#if book.authors.length}<p class="mt-0.5 truncate text-xs text-muted-foreground" title={book.authors.join(", ")}>{book.authors.join(", ")}</p>{/if}
								<p class="mt-0.5 text-xs text-muted-foreground tabular-nums">{label(b.date, true)}</p>
							</li>
						{/each}
					</ul>
				</section>
			{/if}

			{#if stats.devices.length}
				<section aria-labelledby="devices-title">
					<h2 id="devices-title" class="text-base font-semibold">Devices</h2>
					<table class="mt-2 w-full text-left text-[13px]">
						<thead class="text-xs text-muted-foreground">
							<tr><th class="py-1.5 font-normal">Read on</th><th class="py-1.5 pl-2 text-right font-normal">Last {SHOWN} days</th><th class="py-1.5 pl-2 text-right font-normal">Total</th><th class="py-1.5 pl-2 text-right font-normal">Pages</th><th class="hidden py-1.5 pl-2 text-right font-normal sm:table-cell">Last read</th></tr>
						</thead>
						<tbody class="divide-y border-t">
							{#each stats.devices as d (d.device)}
								<tr><td class="max-w-0 w-2/5 truncate py-1.5 pr-2">{d.device ?? "Removed devices"}</td><td class="py-1.5 pl-2 text-right whitespace-nowrap tabular-nums">{d.recent ? duration(d.recent) : "–"}</td><td class="py-1.5 pl-2 text-right whitespace-nowrap tabular-nums">{duration(d.seconds)}</td><td class="py-1.5 pl-2 text-right tabular-nums">{d.pages.toLocaleString()}</td><td class="hidden py-1.5 pl-2 text-right whitespace-nowrap tabular-nums sm:table-cell">{label(d.last)}</td></tr>
							{/each}
						</tbody>
					</table>
				</section>
			{/if}

			{#if stats.years.length}
				<section aria-labelledby="years-title">
					<h2 id="years-title" class="text-base font-semibold">Years</h2>
					<table class="mt-2 w-full text-left text-[13px]">
						<thead class="text-xs text-muted-foreground">
							<tr><th class="py-1.5 font-normal">Year</th><th class="py-1.5 text-right font-normal">Books finished</th><th class="py-1.5 text-right font-normal">Time</th>{#if listens}<th class="py-1.5 text-right font-normal">Listened</th>{/if}<th class="py-1.5 text-right font-normal">Pages</th><th class="py-1.5 text-right font-normal">Days</th></tr>
						</thead>
						<tbody class="divide-y border-t">
							{#each stats.years as y (y.year)}
								<tr><td class="py-1.5">{y.year || "Unknown"}</td><td class="py-1.5 text-right tabular-nums">{y.books}</td><td class="py-1.5 text-right whitespace-nowrap tabular-nums">{duration(y.seconds)}</td>{#if listens}<td class="py-1.5 text-right whitespace-nowrap tabular-nums">{duration(y.listened)}</td>{/if}<td class="py-1.5 text-right tabular-nums">{y.pages.toLocaleString()}</td><td class="py-1.5 text-right tabular-nums">{y.days}</td></tr>
							{/each}
						</tbody>
					</table>
				</section>
			{/if}

			{#if stats.days.length}
			<details class="text-[13px]">
				<summary class="cursor-pointer text-base font-semibold">Numbers and most-read books</summary>
				{#if stats.books.length}
					<table class="mt-4 w-full text-left">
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
				{#if stats.audiobooks.length}
					<table class="mt-4 w-full text-left">
						<thead class="text-xs text-muted-foreground">
							<tr><th class="py-1 font-normal">Audiobook</th><th class="py-1 text-right font-normal">Listened</th></tr>
						</thead>
						<tbody class="divide-y">
							{#each stats.audiobooks as b (b.audiobookId)}
								<tr><td class="max-w-0 truncate py-1 pr-2">{b.title}</td><td class="py-1 text-right whitespace-nowrap tabular-nums">{duration(b.listened)}</td></tr>
							{/each}
						</tbody>
					</table>
				{/if}
				<table class="mt-4 w-full text-left">
					<thead class="text-xs text-muted-foreground">
						<tr><th class="py-1 font-normal">Month</th><th class="py-1 text-right font-normal">Time</th>{#if listens}<th class="py-1 text-right font-normal">Listened</th>{/if}<th class="py-1 text-right font-normal">Pages</th><th class="py-1 text-right font-normal">Days</th></tr>
					</thead>
					<tbody class="divide-y">
						{#each stats.months.filter(total).reverse() as m (m.month)}
							<tr><td class="py-1">{monthName(m.month, true)}</td><td class="py-1 text-right tabular-nums">{duration(m.seconds)}</td>{#if listens}<td class="py-1 text-right tabular-nums">{duration(m.listened)}</td>{/if}<td class="py-1 text-right tabular-nums">{m.pages}</td><td class="py-1 text-right tabular-nums">{m.days}</td></tr>
						{/each}
					</tbody>
				</table>
				<table class="mt-4 w-full text-left">
					<thead class="text-xs text-muted-foreground">
						<tr><th class="py-1 font-normal">Day</th><th class="py-1 text-right font-normal">Time</th>{#if listens}<th class="py-1 text-right font-normal">Listened</th>{/if}<th class="py-1 text-right font-normal">Pages</th>{#if daily}<th class="py-1 text-right font-normal">Goal</th>{/if}</tr>
					</thead>
					<tbody class="divide-y">
						{#each days.filter((d) => d.pages || d.listened).reverse() as d (d.day)}
							<tr><td class="py-1">{label(d.date)}</td><td class="py-1 text-right tabular-nums">{duration(d.seconds)}</td>{#if listens}<td class="py-1 text-right tabular-nums">{duration(d.listened)}</td>{/if}<td class="py-1 text-right tabular-nums">{d.pages}</td>{#if daily}<td class="py-1 text-right">{d.met ? "Reached" : ""}</td>{/if}</tr>
						{/each}
					</tbody>
				</table>
			</details>
			{/if}
		{/if}
	</div>
</div>

<style>
	.listened {
		background: repeating-linear-gradient(-45deg, var(--primary) 0 2px, transparent 2px 5px);
	}
</style>
