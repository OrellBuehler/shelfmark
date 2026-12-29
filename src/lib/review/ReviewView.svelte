<script lang="ts">
	import { beforeNavigate, goto } from "$app/navigation";
	import ArrowDown from "@lucide/svelte/icons/arrow-down";
	import ArrowLeft from "@lucide/svelte/icons/arrow-left";
	import ArrowUp from "@lucide/svelte/icons/arrow-up";
	import BoldIcon from "@lucide/svelte/icons/bold";
	import BookX from "@lucide/svelte/icons/book-x";
	import Check from "@lucide/svelte/icons/check";
	import ChevronLeft from "@lucide/svelte/icons/chevron-left";
	import ChevronRight from "@lucide/svelte/icons/chevron-right";
	import ItalicIcon from "@lucide/svelte/icons/italic";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import Plus from "@lucide/svelte/icons/plus";
	import Sparkles from "@lucide/svelte/icons/sparkles";
	import SquareDashed from "@lucide/svelte/icons/square-dashed";
	import Trash from "@lucide/svelte/icons/trash";
	import Undo2 from "@lucide/svelte/icons/undo-2";
	import { onDestroy, onMount, untrack } from "svelte";
	import * as AlertDialog from "#lib/components/ui/alert-dialog";
	import { Button } from "#lib/components/ui/button";
	import { Input } from "#lib/components/ui/input";
	import * as Resizable from "#lib/components/ui/resizable";
	import * as Select from "#lib/components/ui/select";
	import * as ToggleGroup from "#lib/components/ui/toggle-group";
	import { plural } from "#lib/format";
	import { phone } from "#lib/phone";
	import ToolButton from "#lib/reader/ToolButton.svelte";
	import BlockView from "./BlockView.svelte";
	import PageView from "./PageView.svelte";
	import { isWritten, kindOf, KINDS, Review, type Kind } from "./review.svelte";

	let { id }: { id: number } = $props();

	const review = untrack(() => new Review(id));

	let leaving = $state<string | null>(null);
	let offering = $state(false);
	let picked = $state("");
	let marks = $state({ bold: false, italic: false });
	let list = $state<HTMLElement>();

	const item = $derived(review.current);
	const written = $derived(!!item && isWritten(item.block));
	const kind = $derived(item ? kindOf(item.block.shape) : null);
	const numbered = $derived(item && typeof item.block.shape === "object" && "numbered" in item.block.shape ? item.block.shape.numbered : null);
	const reader = $derived(review.readers.find((r) => r.id === picked) ?? review.readers[0]);
	const place = $derived(item ? review.visible.indexOf(item) : -1);
	const styled = $derived(!!item && kind !== "page" && !kind?.startsWith("heading-"));

	onMount(() => void review.load());

	onDestroy(() => {
		document.title = "Shelfmark";
		review.stop();
	});

	$effect(() => {
		document.title = review.title ? `${review.title} · Shelfmark` : "Shelfmark";
	});

	$effect(() => {
		void review.page;
		list?.scrollTo({ top: 0 });
	});

	beforeNavigate((navigation) => {
		if (!review.dirty) return;
		navigation.cancel();
		if (navigation.type !== "leave") leaving = navigation.to?.url.href ?? "/";
	});

	async function leave(save: boolean) {
		const to = leaving ?? "/";
		if (save && !(await review.save())) return;
		if (!save) review.discard();
		leaving = null;
		await goto(to);
	}

	function readMarks() {
		marks = { bold: document.queryCommandState("bold"), italic: document.queryCommandState("italic") };
	}

	function style(command: "bold" | "italic") {
		document.execCommand(command);
		readMarks();
	}

	function onkeydown(e: KeyboardEvent) {
		if (review.status !== "ready" || review.saving || leaving !== null || offering) return;
		const mod = e.ctrlKey || e.metaKey;
		const key = e.key.toLowerCase();
		if (mod && key === "s") void review.save();
		else if (mod && !e.shiftKey && key === "z") review.undo();
		else if (mod && key === "enter") review.confirm();
		else if (!mod && key === "pageup") review.turn(review.page - 1);
		else if (!mod && key === "pagedown") review.turn(review.page + 1);
		else return;
		e.preventDefault();
	}
</script>

<svelte:window {onkeydown} />
<svelte:document onselectionchange={readMarks} />

<div class="flex h-full flex-col">
	<header class="flex h-12 shrink-0 items-center gap-1 border-b px-2 sm:px-3">
		<ToolButton label="Back to library" onclick={() => goto("/")}><ArrowLeft /></ToolButton>
		<div class="mx-2 min-w-0 flex-1">
			<p class="truncate text-[13px] leading-tight font-medium">{review.title}</p>
			<p class="truncate text-xs leading-tight text-muted-foreground">Check the conversion</p>
		</div>
		{#if review.status === "ready"}
			<ToolButton label="Undo" shortcut="Ctrl+Z" disabled={!review.canUndo || review.saving} onclick={() => review.undo()}><Undo2 /></ToolButton>
			<Button size="sm" disabled={!review.dirty || review.saving || !!review.asking} onclick={() => review.save()}>
				{#if review.saving}<LoaderCircle class="animate-spin" />{/if}Save
			</Button>
		{/if}
	</header>

	{#if review.status === "loading"}
		<div class="grid flex-1 place-items-center"><LoaderCircle class="size-6 animate-spin text-muted-foreground" /></div>
	{:else if review.status === "error"}
		<div class="flex flex-1 flex-col items-center justify-center gap-4 p-6 text-center">
			<BookX class="size-10 text-muted-foreground" />
			<p class="max-w-sm text-sm text-muted-foreground">{review.error}</p>
			<Button variant="outline" onclick={() => goto("/")}>Back to library</Button>
		</div>
	{:else}
		<div class="min-h-0 flex-1" inert={review.saving}>
			{#key phone.current}
				<Resizable.PaneGroup direction={phone.current ? "vertical" : "horizontal"}>
					<Resizable.Pane defaultSize={phone.current ? 40 : 50} minSize={20}>
						<PageView {review} />
					</Resizable.Pane>
					<Resizable.Handle withHandle />
					<Resizable.Pane minSize={30} class="flex flex-col">
						{#if review.spots.length}
							<div class="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-2 border-b bg-card px-3 py-2">
								<div class="min-w-40 flex-1">
									{#if review.active && !review.active.done}
										<p class="text-sm font-medium">{review.active.text ? "Is this text right?" : "Nothing was read here"}</p>
									{:else if review.open}
										<p class="text-sm font-medium">{review.active ? "Checked" : "Some spots need a look"}</p>
									{:else}
										<p class="text-sm font-medium">Everything is checked</p>
									{/if}
									<p class="text-xs text-muted-foreground">{review.open ? `${plural(review.open, "spot")} left` : "No open spots left"}</p>
								</div>
								<div class="flex items-center gap-1">
									{#if review.active && !review.active.done}
										{#if review.active.text}
											<Button size="sm" title="Ctrl+Enter" onclick={() => review.confirm()}><Check />Text is right</Button>
										{:else}
											<Button size="sm" onclick={() => review.addText()}><Plus />Add text</Button>
											<Button size="sm" variant="outline" title="Ctrl+Enter" onclick={() => review.confirm()}>Nothing is missing</Button>
										{/if}
									{/if}
									{#if review.asking}
										<span class="flex items-center gap-1.5 text-xs text-muted-foreground tabular-nums" role="status">
											<LoaderCircle class="size-3.5 animate-spin" /><span class="max-w-40 truncate">{review.asking.name}</span> is reading, {review.asking.done} of {plural(review.asking.total, "page")}
										</span>
										<Button size="sm" variant="outline" onclick={() => review.stop()}>Stop</Button>
									{:else if review.readers.length && review.open}
										<Button size="sm" variant="outline" onclick={() => (offering = true)}><Sparkles />Read again</Button>
									{/if}
									<ToolButton label="Previous spot" disabled={!review.open} onclick={() => review.step(-1)}><ChevronLeft /></ToolButton>
									<ToolButton label="Next spot" disabled={!review.open} onclick={() => review.step(1)}><ChevronRight /></ToolButton>
								</div>
							</div>
						{/if}
						<div class="thin-scroll flex shrink-0 items-center gap-0.5 overflow-x-auto border-b px-2 py-1">
							<Select.Root type="single" value={written ? (kind ?? "") : ""} disabled={!written} onValueChange={(v) => item && review.setKind(item.key, v as Kind)}>
								<Select.Trigger class="w-36 shrink-0" size="sm" aria-label="Type of text">
									<span class="truncate">{kind === "table" ? "Table" : kind === "pictures" ? "Picture" : kind && kind !== "page" ? KINDS[kind] : "Type of text"}</span>
								</Select.Trigger>
								<Select.Content>
									{#each Object.entries(KINDS) as [value, label] (value)}
										<Select.Item {value} {label}>{label}</Select.Item>
									{/each}
								</Select.Content>
							</Select.Root>
							{#if item && numbered !== null}
								<Input
									type="number"
									min="0"
									value={numbered}
									class="ml-1 h-8 w-20 shrink-0"
									aria-label="Number"
									onchange={(e) => review.setNumber(item.key, e.currentTarget.valueAsNumber)}
								/>
							{/if}
							<div class="ml-1 flex shrink-0 items-center gap-0.5" role="presentation" onmousedown={(e) => e.preventDefault()}>
								<ToolButton label="Bold" shortcut="Ctrl+B" pressed={styled && marks.bold} disabled={!styled} class="aria-pressed:bg-accent" onclick={() => style("bold")}>
									<BoldIcon />
								</ToolButton>
								<ToolButton label="Italic" shortcut="Ctrl+I" pressed={styled && marks.italic} disabled={!styled} class="aria-pressed:bg-accent" onclick={() => style("italic")}>
									<ItalicIcon />
								</ToolButton>
								<ToolButton label="In a box" pressed={!!item?.block.boxed} disabled={!item} class="aria-pressed:bg-accent" onclick={() => item && review.edit(item.key, (block) => ({ ...block, boxed: !block.boxed }))}>
									<SquareDashed />
								</ToolButton>
								<span class="mx-1 h-5 w-px bg-border"></span>
								<ToolButton label="Move up" disabled={place < 1} onclick={() => item && review.move(item.key, -1)}><ArrowUp /></ToolButton>
								<ToolButton label="Move down" disabled={!item || place === review.visible.length - 1} onclick={() => item && review.move(item.key, 1)}>
									<ArrowDown />
								</ToolButton>
								<ToolButton label="Add text below" onclick={() => review.addAfter(item?.key ?? review.visible.at(-1)?.key ?? null)}><Plus /></ToolButton>
								<ToolButton label="Delete" disabled={!item} onclick={() => item && review.remove(item.key)}><Trash /></ToolButton>
							</div>
						</div>
						<div bind:this={list} class="thin-scroll min-h-0 flex-1 overflow-y-auto">
							<div class="mx-auto flex max-w-2xl flex-col gap-1.5 p-3">
								{#each review.visible as entry (entry.key)}
									<BlockView {review} item={entry} />
								{:else}
									<p class="py-10 text-center text-sm text-muted-foreground">The EPUB has no text from this page.</p>
								{/each}
							</div>
						</div>
					</Resizable.Pane>
				</Resizable.PaneGroup>
			{/key}
		</div>
	{/if}
</div>

<AlertDialog.Root open={leaving !== null} onOpenChange={(open) => !open && (leaving = null)}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title>Save your changes?</AlertDialog.Title>
			<AlertDialog.Description>Your corrections are not in the EPUB yet.</AlertDialog.Description>
		</AlertDialog.Header>
		<AlertDialog.Footer>
			<AlertDialog.Cancel disabled={review.saving}>Keep editing</AlertDialog.Cancel>
			<Button variant="outline" disabled={review.saving} onclick={() => leave(false)}>Discard</Button>
			<Button disabled={review.saving || !!review.asking} onclick={() => leave(true)}>Save</Button>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>

<AlertDialog.Root bind:open={offering}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title><span class="break-words">Let {reader?.name} read {plural(review.open, "spot")}?</span></AlertDialog.Title>
			<AlertDialog.Description>
				Shelfmark sends pictures and the text of {plural(review.unsure.length, "page")} to {reader?.host}.
				{#if reader?.id === "claude"}
					This costs about {review.price}, billed to your API key.
				{:else}
					{reader?.billed ? "The service may bill this to your API key." : "Without a fast graphics card, a page can take several minutes."}
				{/if}
				The model corrects the text, and you check it before you save.
			</AlertDialog.Description>
		</AlertDialog.Header>
		{#if review.readers.length > 1}
			<ToggleGroup.Root type="single" variant="outline" class="w-full" aria-label="Model" bind:value={() => reader.id, (v) => v && (picked = v)}>
				{#each review.readers as { id, name } (id)}
					<ToggleGroup.Item value={id} class="min-w-0 flex-1"><span class="truncate">{name}</span></ToggleGroup.Item>
				{/each}
			</ToggleGroup.Root>
		{/if}
		<AlertDialog.Footer>
			<AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
			<Button
				onclick={() => {
					offering = false;
					void review.ask(reader);
				}}
			>
				Send
			</Button>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>
