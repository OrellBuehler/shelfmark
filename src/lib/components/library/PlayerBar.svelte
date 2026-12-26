<script lang="ts">
	import Bookmark from "@lucide/svelte/icons/bookmark";
	import BookmarkPlus from "@lucide/svelte/icons/bookmark-plus";
	import ListOrdered from "@lucide/svelte/icons/list-ordered";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import Moon from "@lucide/svelte/icons/moon";
	import Pause from "@lucide/svelte/icons/pause";
	import Play from "@lucide/svelte/icons/play";
	import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
	import RotateCw from "@lucide/svelte/icons/rotate-cw";
	import SkipBack from "@lucide/svelte/icons/skip-back";
	import SkipForward from "@lucide/svelte/icons/skip-forward";
	import Trash2 from "@lucide/svelte/icons/trash-2";
	import X from "@lucide/svelte/icons/x";
	import { tick } from "svelte";
	import { appearance } from "#lib/appearance.svelte";
	import { Button } from "#lib/components/ui/button";
	import * as DropdownMenu from "#lib/components/ui/dropdown-menu";
	import * as Popover from "#lib/components/ui/popover";
	import { formatClock, formatDuration } from "#lib/format";
	import { phone } from "#lib/phone";
	import { BACK_MS, FORWARD_MS, RATES, player } from "#lib/stores/player.svelte";
	import { cn } from "#lib/utils";
	import Cover from "./Cover.svelte";
	import IconButton from "./IconButton.svelte";
	import PhoneSheet from "./PhoneSheet.svelte";

	const LOOK = "dark scheme-dark bg-background text-foreground in-[.dark]:bg-soft";

	let dragging = $state<number | null>(null);
	let listOpen = $state(false);
	let marksOpen = $state(false);
	let expanded = $state(false);
	let list = $state<HTMLOListElement | null>(null);

	const span = $derived(
		player.chapter ? { start: player.chapter.start, end: player.chapter.end } : { start: 0, end: player.duration }
	);
	const length = $derived(Math.max(1, span.end - span.start));
	const shown = $derived(dragging ?? Math.min(length, Math.max(0, player.position - span.start)));
	const left = $derived(Math.max(0, player.duration - player.position) / player.rate);
	const sleepLeft = $derived(player.sleepAt === null ? null : Math.max(0, player.sleepAt - player.now));

	$effect(() => {
		if (!listOpen) return;
		void tick().then(() => list?.querySelector('[aria-current="true"]')?.scrollIntoView({ block: "center" }));
	});
</script>

{#snippet toggle(big = false)}
	<Button
		size="icon"
		class={cn("size-9 rounded-full", big && "size-16 [&_svg]:size-7!")}
		aria-label={player.playing ? "Pause" : "Play"}
		onclick={() => player.toggle()}
	>
		{#if player.loading && player.playing}<LoaderCircle class="animate-spin" />{:else if player.playing}<Pause />{:else}<Play />{/if}
	</Button>
{/snippet}

{#snippet transport(big = false)}
	{@const size = big ? "icon-lg" : "icon-sm"}
	{@const look = big ? "[&_svg]:size-6!" : ""}
	<div class={cn("flex items-center gap-1", big && "justify-center gap-3")}>
		<IconButton label="Previous chapter" side="top" icon={SkipBack} {size} class={look} disabled={!player.chapters.length} onclick={() => player.previousChapter()} />
		<IconButton label="Back {BACK_MS / 1000} seconds" side="top" icon={RotateCcw} {size} class={look} onclick={() => player.skip(-BACK_MS)} />
		{@render toggle(big)}
		<IconButton label="Forward {FORWARD_MS / 1000} seconds" side="top" icon={RotateCw} {size} class={look} onclick={() => player.skip(FORWARD_MS)} />
		<IconButton
			label="Next chapter"
			side="top"
			icon={SkipForward}
			{size}
			class={look}
			disabled={player.chapterIndex + 1 >= player.chapters.length}
			onclick={() => player.nextChapter()}
		/>
	</div>
{/snippet}

{#snippet seek()}
	<div class="flex w-full max-w-xl items-center gap-2 text-[11px] text-muted-foreground tabular-nums">
		<span class="w-14 text-right">{formatClock(shown)}</span>
		<input
			type="range"
			class="h-1.5 min-w-0 phone:h-8 flex-1 cursor-pointer accent-ribbon"
			min="0"
			max={length}
			step="1000"
			value={shown}
			oninput={(e) => (dragging = Number(e.currentTarget.value))}
			onchange={(e) => {
				dragging = null;
				player.seek(span.start + Number(e.currentTarget.value));
			}}
			aria-label={player.chapter ? "Position in chapter" : "Position"}
			aria-valuetext={formatClock(shown)}
		/>
		<span class="w-14">-{formatClock(Math.max(0, length - shown))}</span>
	</div>
{/snippet}

{#snippet extras()}
	{#if player.chapters.length}
		<Popover.Root bind:open={listOpen}>
			<Popover.Trigger>
				{#snippet child({ props })}
					<Button {...props} variant="ghost" size="icon-sm" aria-label="Chapters" title="Chapters">
						<ListOrdered />
					</Button>
				{/snippet}
			</Popover.Trigger>
			<Popover.Content side="top" align="end" collisionPadding={8} class="w-80 p-1">
				<ol bind:this={list} class="max-h-96 overflow-y-auto text-[13px]">
					{#each player.chapters as c, i (i)}
						<li>
							<button
								type="button"
								aria-current={i === player.chapterIndex}
								class={cn(
									"flex w-full items-baseline gap-2 rounded-sm px-2 py-1 pointer-coarse:py-2.5 text-left outline-none hover:bg-accent focus-visible:bg-accent",
									i === player.chapterIndex && "bg-accent/60 font-medium"
								)}
								onclick={() => {
									player.seek(c.start);
									player.play();
									listOpen = false;
								}}
							>
								<span class="min-w-0 flex-1 truncate" title={c.title}>{c.title}</span>
								<span class="text-xs text-muted-foreground tabular-nums">{formatClock(c.start)}</span>
							</button>
						</li>
					{/each}
				</ol>
			</Popover.Content>
		</Popover.Root>
	{/if}
	<Popover.Root bind:open={marksOpen}>
		<Popover.Trigger>
			{#snippet child({ props })}
				<Button {...props} variant="ghost" size="icon-sm" aria-label="Bookmarks" title="Bookmarks">
					<Bookmark class={player.bookmarks.length ? "fill-ribbon text-ribbon" : ""} />
				</Button>
			{/snippet}
		</Popover.Trigger>
		<Popover.Content side="top" align="end" collisionPadding={8} class="w-80 gap-0 p-1 text-[13px]">
			<Button variant="ghost" size="sm" class="w-full justify-start px-2" onclick={() => player.bookmark()}>
				<BookmarkPlus />Bookmark {formatClock(player.position)}
			</Button>
			{#if player.bookmarks.length}
				<ul class="mt-1 max-h-96 overflow-y-auto border-t pt-1">
					{#each player.bookmarks as b (b.id)}
						{@const name = b.text || b.chapter || "Bookmark"}
						{@const at = Number(b.position) * 1000}
						<li class="flex items-center">
							<button
								type="button"
								class="flex min-w-0 flex-1 items-baseline gap-2 rounded-sm px-2 py-1 pointer-coarse:py-2.5 text-left outline-none hover:bg-accent focus-visible:bg-accent"
								onclick={() => {
									player.seek(at);
									player.play();
									marksOpen = false;
								}}
							>
								<span class="min-w-0 flex-1 truncate" title={name}>{name}</span>
								<span class="text-xs text-muted-foreground tabular-nums">{formatClock(at)}</span>
							</button>
							<IconButton label="Delete bookmark at {formatClock(at)}" side="left" icon={Trash2} onclick={() => player.removeBookmark(b)} />
						</li>
					{/each}
				</ul>
			{/if}
		</Popover.Content>
	</Popover.Root>
	<DropdownMenu.Root>
		<DropdownMenu.Trigger>
			{#snippet child({ props })}
				<Button {...props} variant="ghost" size="sm" class="w-12 px-1 tabular-nums" aria-label="Playback speed" title="Playback speed">
					{player.rate}×
				</Button>
			{/snippet}
		</DropdownMenu.Trigger>
		<DropdownMenu.Content side="top" align="end" class="w-28">
			<DropdownMenu.RadioGroup value={String(player.rate)} onValueChange={(v) => player.setRate(Number(v))}>
				{#each RATES as r (r)}
					<DropdownMenu.RadioItem value={String(r)} closeOnSelect>{r}×</DropdownMenu.RadioItem>
				{/each}
			</DropdownMenu.RadioGroup>
		</DropdownMenu.Content>
	</DropdownMenu.Root>
	<DropdownMenu.Root>
		<DropdownMenu.Trigger>
			{#snippet child({ props })}
				<Button
					{...props}
					variant="ghost"
					size="sm"
					class={cn("gap-1 px-2 tabular-nums", player.sleeping && "text-primary")}
					aria-label="Sleep timer"
					title="Sleep timer"
				>
					<Moon />
					{#if sleepLeft !== null}{formatClock(sleepLeft)}{:else if player.sleepChapter !== null}<span class="text-xs">Chapter</span>{/if}
				</Button>
			{/snippet}
		</DropdownMenu.Trigger>
		<DropdownMenu.Content side="top" align="end" class="w-48">
			<DropdownMenu.Label class="px-2 py-1 text-xs font-normal text-muted-foreground">Pause after</DropdownMenu.Label>
			{#each [15, 30, 45, 60, 90] as m (m)}
				<DropdownMenu.Item onSelect={() => player.sleepIn(m)}>{m} minutes</DropdownMenu.Item>
			{/each}
			{#if player.chapters.length}
				<DropdownMenu.Item onSelect={() => player.sleepAtChapterEnd()}>End of this chapter</DropdownMenu.Item>
			{/if}
			{#if player.sleeping}
				<DropdownMenu.Separator />
				<DropdownMenu.Item onSelect={() => player.sleepIn(null)}>Turn off</DropdownMenu.Item>
			{/if}
		</DropdownMenu.Content>
	</DropdownMenu.Root>
{/snippet}

{#if player.entry && phone.current}
	{@const entry = player.entry}
	<div data-theme={appearance.theme} class={cn(LOOK, "relative mx-2.5 mb-2 flex h-15 shrink-0 items-center gap-1 overflow-hidden rounded-2xl pr-2")} role="region" aria-label="Audiobook player">
		<div class="absolute bottom-0 left-0 h-0.75 bg-ribbon" style="width:{(player.position / Math.max(1, player.duration)) * 100}%"></div>
		<button
			type="button"
			class="flex min-w-0 flex-1 items-center gap-3 self-stretch pl-2 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
			aria-label="Open the player"
			aria-haspopup="dialog"
			onclick={() => (expanded = true)}
		>
			<Cover book={entry} width={96} class="size-11 shrink-0 rounded-lg" />
			<span class="min-w-0">
				<span class="block truncate text-sm font-medium">{player.title}</span>
				<span class="block truncate text-xs text-muted-foreground">{player.chapter?.title ?? player.authors.join(", ")}</span>
			</span>
		</button>
		<IconButton label="Back {BACK_MS / 1000} seconds" side="top" icon={RotateCcw} size="icon-lg" onclick={() => player.skip(-BACK_MS)} />
		{@render toggle()}
		<IconButton label="Close player" side="top" icon={X} size="icon-lg" onclick={() => player.close()} />
	</div>
	<PhoneSheet open={expanded} title="Now playing" onclose={() => (expanded = false)} class="max-h-[calc(100dvh-1rem)]">
		<div class="flex flex-col items-center gap-5 overflow-y-auto px-5 pt-5 pb-6">
			<Cover book={entry} width={600} eager class="size-[min(16rem,34dvh)] shrink-0 rounded-md shadow-lg shadow-black/20" />
			<div class="w-full text-center">
				<p class="text-lg leading-snug font-semibold text-balance">{player.title}</p>
				<p class="mt-1 truncate text-[13px] text-muted-foreground">{player.authors.join(", ")}</p>
				{#if player.chapter}<p class="mt-1 truncate text-[13px]">{player.chapter.title}</p>{/if}
			</div>
			{@render seek()}
			{@render transport(true)}
			<div class="flex w-full items-center justify-between gap-2">
				<span class="text-xs text-muted-foreground tabular-nums">{formatDuration(left)} left</span>
				<div class="flex items-center gap-1">{@render extras()}</div>
			</div>
		</div>
	</PhoneSheet>
{:else if player.entry}
	{@const entry = player.entry}
	<div data-theme={appearance.theme} class={cn(LOOK, "flex h-17 shrink-0 items-center gap-4 rounded-2xl pr-3 pl-2.5")} role="region" aria-label="Audiobook player">
		<div class="flex w-64 min-w-0 shrink items-center gap-2.5">
			<Cover book={entry} width={96} class="size-12 shrink-0 rounded-lg" />
			<div class="min-w-0">
				<p class="truncate text-sm font-semibold" title={player.title}>{player.title}</p>
				<p class="truncate text-xs text-muted-foreground" title={player.chapter?.title ?? player.authors.join(", ")}>
					{player.chapter?.title ?? player.authors.join(", ")}
				</p>
			</div>
		</div>

		<div class="flex min-w-0 flex-1 flex-col items-center gap-0.5">
			{@render transport()}
			{@render seek()}
		</div>

		<div class="flex shrink-0 items-center gap-1">
			<span class="mr-1 hidden text-xs text-muted-foreground tabular-nums xl:inline">{formatDuration(left)} left</span>
			{@render extras()}
			<IconButton label="Close player" side="top" icon={X} onclick={() => player.close()} />
		</div>
	</div>
{/if}
