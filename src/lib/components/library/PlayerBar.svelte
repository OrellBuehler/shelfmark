<script lang="ts">
	import ListOrdered from "@lucide/svelte/icons/list-ordered";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import Moon from "@lucide/svelte/icons/moon";
	import Pause from "@lucide/svelte/icons/pause";
	import Play from "@lucide/svelte/icons/play";
	import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
	import RotateCw from "@lucide/svelte/icons/rotate-cw";
	import SkipBack from "@lucide/svelte/icons/skip-back";
	import SkipForward from "@lucide/svelte/icons/skip-forward";
	import X from "@lucide/svelte/icons/x";
	import { tick } from "svelte";
	import { Button } from "#lib/components/ui/button";
	import * as DropdownMenu from "#lib/components/ui/dropdown-menu";
	import * as Popover from "#lib/components/ui/popover";
	import { formatClock, formatDuration } from "#lib/format";
	import { BACK_MS, FORWARD_MS, RATES, player } from "#lib/stores/player.svelte";
	import { cn } from "#lib/utils";
	import Cover from "./Cover.svelte";
	import IconButton from "./IconButton.svelte";

	let dragging = $state<number | null>(null);
	let listOpen = $state(false);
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

{#if player.entry}
	{@const entry = player.entry}
	<div class="flex h-16 shrink-0 items-center gap-4 border-t bg-sidebar px-3" role="region" aria-label="Audiobook player">
		<div class="flex w-64 min-w-0 shrink items-center gap-2.5">
			<Cover book={entry} width={96} class="size-11 shrink-0 rounded" />
			<div class="min-w-0">
				<p class="truncate text-sm font-medium" title={player.title}>{player.title}</p>
				<p class="truncate text-xs text-muted-foreground" title={player.chapter?.title ?? player.authors.join(", ")}>
					{player.chapter?.title ?? player.authors.join(", ")}
				</p>
			</div>
		</div>

		<div class="flex min-w-0 flex-1 flex-col items-center gap-0.5">
			<div class="flex items-center gap-1">
				<IconButton label="Previous chapter" side="top" icon={SkipBack} disabled={!player.chapters.length} onclick={() => player.previousChapter()} />
				<IconButton label="Back {BACK_MS / 1000} seconds" side="top" icon={RotateCcw} onclick={() => player.skip(-BACK_MS)} />
				<Button
					size="icon"
					class="size-9 rounded-full"
					aria-label={player.playing ? "Pause" : "Play"}
					onclick={() => player.toggle()}
				>
					{#if player.loading && player.playing}<LoaderCircle class="animate-spin" />{:else if player.playing}<Pause />{:else}<Play />{/if}
				</Button>
				<IconButton label="Forward {FORWARD_MS / 1000} seconds" side="top" icon={RotateCw} onclick={() => player.skip(FORWARD_MS)} />
				<IconButton
					label="Next chapter"
					side="top"
					icon={SkipForward}
					disabled={player.chapterIndex + 1 >= player.chapters.length}
					onclick={() => player.nextChapter()}
				/>
			</div>
			<div class="flex w-full max-w-xl items-center gap-2 text-[11px] text-muted-foreground tabular-nums">
				<span class="w-14 text-right">{formatClock(shown)}</span>
				<input
					type="range"
					class="h-1.5 min-w-0 flex-1 cursor-pointer accent-primary"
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
		</div>

		<div class="flex shrink-0 items-center gap-1">
			<span class="mr-1 hidden text-xs text-muted-foreground tabular-nums xl:inline">{formatDuration(left)} left</span>
			{#if player.chapters.length}
				<Popover.Root bind:open={listOpen}>
					<Popover.Trigger>
						{#snippet child({ props })}
							<Button {...props} variant="ghost" size="icon-sm" aria-label="Chapters" title="Chapters">
								<ListOrdered />
							</Button>
						{/snippet}
					</Popover.Trigger>
					<Popover.Content side="top" align="end" class="w-80 p-1">
						<ol bind:this={list} class="max-h-96 overflow-y-auto text-[13px]">
							{#each player.chapters as c, i (i)}
								<li>
									<button
										type="button"
										aria-current={i === player.chapterIndex}
										class={cn(
											"flex w-full items-baseline gap-2 rounded-sm px-2 py-1 text-left outline-none hover:bg-accent focus-visible:bg-accent",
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
							class={cn("gap-1 px-2 tabular-nums", player.sleeping && "text-brand")}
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
			<IconButton label="Close player" side="top" icon={X} onclick={() => player.close()} />
		</div>
	</div>
{/if}
