<script lang="ts">
	import Trash from "@lucide/svelte/icons/trash";
	import { createVirtualizer, defaultRangeExtractor } from "@tanstack/svelte-virtual";
	import { onMount, untrack } from "svelte";
	import { toast } from "svelte-sonner";
	import * as AlertDialog from "#lib/components/ui/alert-dialog";
	import { Button } from "#lib/components/ui/button";
	import { Checkbox } from "#lib/components/ui/checkbox";
	import * as Dialog from "#lib/components/ui/dialog";
	import { Input } from "#lib/components/ui/input";
	import { baseName, errorMessage, formatSize, formatTimestamp, plural } from "#lib/format";
	import { kindle, type DeviceFile, type DeviceFiles, type KindleDevice } from "#lib/kindle";
	import { phone } from "#lib/phone";
	import { cn } from "#lib/utils";

	let { device, onclose, onchange }: { device: KindleDevice; onclose: () => void; onchange: () => Promise<unknown> } = $props();

	type Filter = "all" | "library" | "unmatched";

	const FILTERS: { value: Filter; label: string }[] = [
		{ value: "all", label: "All" },
		{ value: "library", label: "In your library" },
		{ value: "unmatched", label: "Not matched" }
	];
	const ROW = 68;
	const LINK = "shrink-0 rounded font-medium underline underline-offset-2 outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50";

	let data = $state.raw<DeviceFiles | null>(null);
	let loadError = $state("");
	let error = $state("");
	let busy = $state(false);
	let query = $state("");
	let filter = $state<Filter>("all");
	let selected = $state.raw(new Set<string>());
	let removal = $state.raw<DeviceFile[]>([]);
	let confirming = $state(false);
	let el = $state<HTMLDivElement | null>(null);
	let held = "";
	let confirmed = false;

	const indexed = $derived(
		(data?.files ?? []).map((file) => ({ file, text: [file.title, file.authors, file.path, file.bookTitle].join("\n").toLowerCase() }))
	);
	const shown = $derived.by(() => {
		const words = query.toLowerCase().split(/\s+/).filter(Boolean);
		return indexed
			.filter(({ file, text }) => (filter === "all" || linked(file) === (filter === "library")) && words.every((w) => text.includes(w)))
			.map((i) => i.file);
	});
	const listed = $derived(!!data && !loadError);
	const picked = $derived(listed ? shown.filter((f) => selected.has(f.path)) : []);
	const removable = $derived(picked.filter((f) => !f.removing));
	const waiting = $derived(picked.filter((f) => f.removing));
	const allPicked = $derived(!!shown.length && picked.length === shown.length);
	const unmatched = $derived(removal.filter((f) => !linked(f)).length);

	const virtualizer = createVirtualizer<HTMLDivElement, HTMLDivElement>({
		count: 0,
		getScrollElement: () => el,
		estimateSize: () => ROW,
		overscan: 8,
		rangeExtractor: (range) => {
			const indexes = defaultRangeExtractor(range);
			const at = held ? shown.findIndex((f) => f.path === held) : -1;
			return at < 0 || indexes.includes(at) ? indexes : [...indexes, at].sort((a, b) => a - b);
		}
	});

	$effect(() => {
		const list = shown;
		const scroller = el;
		untrack(() => {
			if (!scroller) return;
			$virtualizer.setOptions({ count: list.length, getScrollElement: () => scroller, getItemKey: (i) => list[i]?.path ?? i });
			$virtualizer.measure();
		});
	});

	$effect(() => {
		void query;
		void filter;
		if (el) el.scrollTop = 0;
	});

	onMount(() => void load());

	function linked(f: DeviceFile) {
		return f.bookId !== null && !f.unlinked;
	}

	function title(f: DeviceFile) {
		return f.title || baseName(f.path);
	}

	function authors(f: DeviceFile) {
		return f.authors?.split("\n").filter(Boolean).join(", ") ?? "";
	}

	function status(f: DeviceFile) {
		if (f.removing) return "Will be removed at the next sync";
		if (f.unlinked) return "Matching turned off";
		if (f.bookId === null) return "Not matched";
		const book = f.bookTitle ? `“${f.bookTitle}”` : "a book in your library";
		if (f.source === "matched") return `Matched to ${book}`;
		if (f.source === "sent") return "Sent by Shelfmark";
		return "In your library";
	}

	function size(files: DeviceFile[]) {
		return formatSize(files.reduce((n, f) => n + f.size, 0));
	}

	async function load() {
		loadError = "";
		try {
			data = await kindle.deviceFiles(device.target);
			const known = new Set(data.files.map((f) => f.path));
			selected = new Set([...selected].filter((p) => known.has(p)));
		} catch (e) {
			loadError = errorMessage(e);
		}
	}

	async function act(work: () => Promise<unknown>, done: string) {
		if (busy) return;
		busy = true;
		error = "";
		try {
			await work();
			toast.success(done);
		} catch (e) {
			error = errorMessage(e);
		} finally {
			await load();
			busy = false;
			void onchange();
		}
	}

	function toggle(paths: string[], on: boolean) {
		const next = new Set(selected);
		for (const path of paths) {
			if (on) next.add(path);
			else next.delete(path);
		}
		selected = next;
	}

	function rest() {
		el?.focus({ preventScroll: true });
	}

	function ask(files: DeviceFile[]) {
		removal = files;
		confirming = true;
	}

	function remove() {
		const paths = removal.map((f) => f.path);
		void act(async () => {
			await kindle.removeFiles(device.target, paths, true);
			toggle(paths, false);
		}, `${plural(paths.length, "file")} will be removed at the next sync`);
	}

	function takeBack(files: DeviceFile[]) {
		const paths = files.map((f) => f.path);
		rest();
		void act(async () => {
			await kindle.removeFiles(device.target, paths, false);
			toggle(paths, false);
		}, `${plural(paths.length, "file")} will stay on the device`);
	}

	function link(f: DeviceFile, on: boolean) {
		rest();
		void act(() => kindle.linkFile(device.target, f.path, on), on ? "It can be matched again at the next sync" : "No longer matched to that book");
	}
</script>

<Dialog.Root open onOpenChange={(o) => !o && onclose()}>
	<Dialog.Content
		class="flex h-[min(90dvh,760px)] max-w-[calc(100%-1rem)] flex-col gap-0 overflow-hidden p-0 sm:max-w-2xl"
		onOpenAutoFocus={(e) => phone.current && e.preventDefault()}
	>
		<header class="space-y-1 border-b py-3 pr-14 pl-4">
			<Dialog.Title class="truncate text-base font-semibold">On {device.name}</Dialog.Title>
			<Dialog.Description class="text-xs text-muted-foreground">
				{data?.reported ? `As reported ${formatTimestamp(data.reported)}. ` : ""}Changes happen at the device's next sync.
			</Dialog.Description>
		</header>

		<div class="space-y-2 border-b px-4 py-3">
			<div class="flex flex-wrap items-center gap-2">
				<Input type="search" class="h-8 min-w-48 flex-1" placeholder="Search title, author or file name" aria-label="Search files on the device" autocomplete="off" spellcheck={false} bind:value={query} />
				<div class="flex max-w-full flex-wrap rounded-md bg-muted p-0.5" role="group" aria-label="Show">
					{#each FILTERS as f (f.value)}
						<button
							type="button"
							class={cn(
								"rounded px-2.5 py-1 text-xs outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring",
								filter === f.value ? "bg-background font-medium shadow-sm" : "text-muted-foreground hover:text-foreground"
							)}
							aria-pressed={filter === f.value}
							onclick={() => (filter = f.value)}
						>
							{f.label}
						</button>
					{/each}
				</div>
			</div>
			{#if data?.more}
				<p class="text-xs text-muted-foreground">Not all files are listed: the device has more than it reports.</p>
			{/if}
			<div class="flex items-center gap-3 text-xs">
				<label class="flex items-center gap-3">
					<Checkbox
						bind:checked={() => allPicked, (v) => toggle(shown.map((f) => f.path), v)}
						bind:indeterminate={() => !allPicked && !!picked.length, () => {}}
						disabled={!listed || !shown.length}
					/>
					Select all
				</label>
				<span class="ml-auto text-muted-foreground tabular-nums">
					{#if data && !loadError}
						{shown.length === data.files.length ? "" : `${shown.length.toLocaleString()} of `}{plural(data.files.length, "file")} · {size(shown)}
					{/if}
				</span>
			</div>
		</div>

		{#if error}
			<p class="border-b bg-destructive/10 px-4 py-2 text-[13px] text-destructive" role="alert">{error}</p>
		{/if}

		<div
			bind:this={el}
			class="thin-scroll min-h-0 flex-1 overflow-y-auto outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
			role="group"
			aria-label="File list"
			tabindex="-1"
		>
			{#if loadError}
				<div class="space-y-2 p-4">
					<p class="text-[13px] text-destructive" role="alert">{loadError}</p>
					<Button size="sm" variant="outline" onclick={load}>Try again</Button>
				</div>
			{:else if !data}
				<div class="space-y-3 p-4">
					{#each Array(5) as _, i (i)}
						<div class="h-10 animate-pulse rounded-md bg-muted"></div>
					{/each}
				</div>
			{:else if !shown.length}
				<p class="px-4 py-10 text-center text-[13px] text-muted-foreground">{data.files.length ? "No files match" : "No books on the device"}</p>
			{:else}
				<div class="relative w-full" style="height:{$virtualizer.getTotalSize()}px" role="list" aria-label="Files on the device">
					{#each $virtualizer.getVirtualItems() as vi (vi.key)}
						{@const f = shown[vi.index]}
						{#if f}
							<div
								class="absolute top-0 left-0 flex w-full items-center gap-3 border-b px-4"
								style="height:{ROW}px;transform:translateY({vi.start}px)"
								role="listitem"
								aria-setsize={shown.length}
								aria-posinset={vi.index + 1}
								onfocusin={() => (held = f.path)}
							>
								<Checkbox bind:checked={() => selected.has(f.path), (v) => toggle([f.path], v)} aria-label="Select {title(f)}" />
								<div class="min-w-0 flex-1">
									<p class="truncate text-[13px] font-medium" title={title(f)}>{title(f)}</p>
									<p class="truncate text-xs text-muted-foreground" title={f.path}>
										{[authors(f), formatSize(f.size), f.path].filter(Boolean).join(" · ")}
									</p>
									<p class="flex items-center gap-2 text-xs">
										<span class={cn("truncate", f.removing ? "text-destructive" : !linked(f) && "text-muted-foreground")}>{status(f)}</span>
										{#if f.unlinked && !f.removing}
											<button type="button" class={LINK} aria-label="Match {title(f)} again" disabled={busy} onclick={() => link(f, true)}>Match again</button>
										{:else if f.source === "matched" && !f.removing}
											<button type="button" class={LINK} aria-label="{title(f)} is not this book" disabled={busy} onclick={() => link(f, false)}>Not this book</button>
										{/if}
									</p>
								</div>
								{#if f.removing}
									<Button size="xs" variant="outline" aria-label="Keep {title(f)}" disabled={busy} onclick={() => takeBack([f])}>Keep</Button>
								{:else}
									<Button size="icon-xs" variant="ghost" aria-label="Remove {title(f)}" title="Remove from the device" disabled={busy} onclick={() => ask([f])}>
										<Trash />
									</Button>
								{/if}
							</div>
						{/if}
					{/each}
				</div>
			{/if}
		</div>

		<footer class="flex flex-wrap items-center gap-2 border-t px-4 py-3">
			<span class="min-w-0 flex-1 text-xs text-muted-foreground tabular-nums" aria-live="polite">
				{picked.length ? `${picked.length.toLocaleString()} selected · ${size(picked)}` : "Nothing selected"}
			</span>
			{#if waiting.length}
				<Button size="sm" variant="outline" disabled={busy} onclick={() => takeBack(waiting)}>Keep {waiting.length.toLocaleString()}</Button>
			{/if}
			<Button size="sm" variant="destructive" disabled={busy || !removable.length} onclick={() => ask(removable)}>
				<Trash />Remove{removable.length ? ` ${removable.length.toLocaleString()}` : ""}
			</Button>
		</footer>
	</Dialog.Content>
</Dialog.Root>

<AlertDialog.Root bind:open={confirming}>
	<AlertDialog.Content
		size="sm"
		onCloseAutoFocus={(e) => {
			if (!confirmed) return;
			confirmed = false;
			e.preventDefault();
			requestAnimationFrame(rest);
		}}
	>
		<AlertDialog.Header>
			<AlertDialog.Title class="[overflow-wrap:anywhere]">
				Remove {removal.length === 1 ? `“${title(removal[0])}”` : plural(removal.length, "file")}?
			</AlertDialog.Title>
			<AlertDialog.Description class="[overflow-wrap:anywhere]">
				{removal.length === 1 ? "It is" : "They are"} deleted from {device.name} at its next sync.
				{#if unmatched && removal.length === 1}
					Shelfmark has not matched it to a book in the library, so this may be the only copy.
				{:else if unmatched}
					Shelfmark has not matched {unmatched.toLocaleString()} of them to a book in the library, so
					{unmatched === 1 ? "this may be the only copy" : "these may be the only copies"}.
				{/if}
			</AlertDialog.Description>
		</AlertDialog.Header>
		<AlertDialog.Footer>
			<AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
			<AlertDialog.Action
				variant="destructive"
				onclick={() => {
					confirmed = true;
					remove();
					confirming = false;
				}}
			>
				Remove
			</AlertDialog.Action>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>
