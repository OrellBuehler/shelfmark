<script lang="ts">
	import ImagePlus from "@lucide/svelte/icons/image-plus";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import Pencil from "@lucide/svelte/icons/pencil";
	import Plus from "@lucide/svelte/icons/plus";
	import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
	import Trash from "@lucide/svelte/icons/trash";
	import X from "@lucide/svelte/icons/x";
	import { onMount } from "svelte";
	import { toast } from "svelte-sonner";
	import { Button } from "#lib/components/ui/button";
	import { Input } from "#lib/components/ui/input";
	import { Label } from "#lib/components/ui/label";
	import * as Select from "#lib/components/ui/select";
	import { Textarea } from "#lib/components/ui/textarea";
	import { errorMessage, plural } from "#lib/format";
	import type { KindleDevice } from "#lib/kindle";
	import { profiles, type Profile, type Profiles, type ReaderSettings } from "#lib/profiles";
	import { cn } from "#lib/utils";

	let { devices }: { devices: KindleDevice[] } = $props();

	type Options = [string, string][];
	type Field = { key: string; label: string; hint?: string } & (
		| { type: "choice"; options: Options }
		| { type: "flag" }
		| { type: "number"; min: number; max: number; step?: number; unit: string }
		| { type: "text"; placeholder: string }
	);

	const KEEP = "Leave as is";
	const FLAG: Options = [
		["on", "On"],
		["off", "Off"]
	];

	const GROUPS: { id: keyof ReaderSettings; title: string; note: string; fields: Field[] }[] = [
		{
			id: "sleep",
			title: "Sleep screen",
			note: "Used the next time the device sleeps. A Kindle with Special Offers keeps showing its ads.",
			fields: [
				{
					key: "show",
					label: "Shows",
					type: "choice",
					options: [
						["cover", "Cover of the current book"],
						["wallpaper", "One wallpaper"],
						["wallpapers", "A random wallpaper"],
						["progress", "Reading progress"],
						["status", "Book status"],
						["keep", "The last page"]
					]
				},
				{
					key: "message",
					label: "Message",
					type: "choice",
					options: [
						["none", "None"],
						["text", "A fixed text"],
						["highlight", "A random highlight of yours"]
					]
				},
				{
					key: "background",
					label: "Around the picture",
					type: "choice",
					options: [
						["black", "Black"],
						["white", "White"],
						["none", "The last page"]
					]
				},
				{
					key: "fit",
					label: "Picture size",
					type: "choice",
					options: [
						["fit", "Keep proportions"],
						["stretch", "Stretch to fill the screen"]
					]
				}
			]
		},
		{
			id: "library",
			title: "Library view",
			note: "Used at once in KOReader's file browser.",
			fields: [
				{ key: "flat", label: "All books without folders", type: "flag" },
				{
					key: "view",
					label: "Layout",
					type: "choice",
					options: [
						["mosaic_image", "Cover grid"],
						["list_image_meta", "List with covers and details"],
						["list_only_meta", "List with details"],
						["list_image_filename", "List with covers and file names"],
						["classic", "Plain list of file names"]
					]
				},
				{
					key: "sort",
					label: "Sorted by",
					type: "choice",
					options: [
						["title", "Title"],
						["authors", "Author"],
						["series", "Series"],
						["access", "Last read"],
						["date", "Date changed"],
						["percent_unopened_first", "Progress, unopened first"],
						["percent_unopened_last", "Progress, unopened last"],
						["natural", "File name"],
						["strcoll", "File name, letter by letter"],
						["size", "Size"],
						["type", "Type"]
					]
				},
				{ key: "reverse", label: "Reverse order", type: "flag" },
				{ key: "hidden", label: "Show hidden files", type: "flag" },
				{ key: "unsupported", label: "Show files KOReader cannot open", type: "flag" }
			]
		},
		{
			id: "reading",
			title: "Reading defaults",
			note: "Font, size, spacing and margins apply to books not opened before; a book keeps what it was opened with.",
			fields: [
				{ key: "font", label: "Font", type: "text", placeholder: "Noto Serif", hint: "The name as in KOReader's font menu." },
				{ key: "size", label: "Font size", type: "number", min: 12, max: 44, step: 0.5, unit: "12 to 44" },
				{ key: "spacing", label: "Line spacing", type: "number", min: 70, max: 200, unit: "70 to 200 %" },
				{ key: "margin", label: "Page margins", type: "number", min: 0, max: 100, unit: "0 to 100" },
				{ key: "night", label: "Night mode", type: "flag" },
				{ key: "clock12", label: "12-hour clock", type: "flag" }
			]
		},
		{
			id: "device",
			title: "Device",
			note: "Light and warmth are set once when the settings change; the device stays adjustable. Sleep time and language need a restart of KOReader, which the plugin offers.",
			fields: [
				{ key: "suspend", label: "Sleeps after", type: "number", min: 1, max: 240, unit: "minutes" },
				{ key: "light", label: "Front light", type: "number", min: 0, max: 100, unit: "0 to 100 %" },
				{ key: "warmth", label: "Warmth", type: "number", min: 0, max: 100, unit: "0 to 100 %" },
				{ key: "language", label: "Language", type: "text", placeholder: "en", hint: "KOReader's code, such as en, de or fr." }
			]
		},
		{
			id: "files",
			title: "Folders and collections",
			note: "Folders apply to books Shelfmark sent. Collections are made when at least two books on the device share a series or tag; your own collections are left alone.",
			fields: [
				{
					key: "folders",
					label: "Folders",
					type: "choice",
					options: [
						["none", "No folders"],
						["author", "By author"],
						["series", "By series"],
						["author_series", "By author, then series"]
					]
				},
				{
					key: "collections",
					label: "Collections",
					type: "choice",
					options: [
						["none", "None"],
						["series", "For series"],
						["tags", "For tags"],
						["both", "For series and tags"]
					]
				}
			]
		}
	];

	let data = $state.raw<Profiles | null>(null);
	let loadError = $state("");
	let error = $state("");
	let busy = $state(false);
	let editing = $state<number | "new" | null>(null);
	let name = $state("");
	let form = $state<Record<string, Record<string, string>>>({});
	let wallpaper = $state<number | null>(null);
	let text = $state("");
	let deleting = $state<number | null>(null);
	let picker: HTMLInputElement | undefined = $state();

	const readers = $derived(devices.filter((d) => d.kind === "koreader"));

	onMount(() => void load());

	async function load() {
		loadError = "";
		try {
			data = await profiles.list();
		} catch (e) {
			loadError = errorMessage(e);
		}
	}

	async function run(work: () => Promise<unknown>, done?: string) {
		if (busy) return false;
		busy = true;
		error = "";
		let ok = true;
		try {
			await work();
			if (done) toast.success(done);
		} catch (e) {
			error = errorMessage(e);
			ok = false;
		} finally {
			busy = false;
			await load();
		}
		return ok;
	}

	function edit(profile: Profile | null) {
		const settings = (profile?.settings ?? {}) as Record<string, Record<string, unknown> | undefined>;
		const next: Record<string, Record<string, string>> = {};
		for (const group of GROUPS) {
			const values = settings[group.id] ?? {};
			next[group.id] = {};
			for (const field of group.fields) {
				const value = values[field.key];
				next[group.id][field.key] = value === undefined || value === null ? "" : field.type === "flag" ? (value ? "on" : "off") : String(value);
			}
		}
		form = next;
		wallpaper = profile?.settings.sleep?.wallpaper ?? null;
		text = profile?.settings.sleep?.text ?? "";
		name = profile?.name ?? "";
		editing = profile?.id ?? "new";
		error = "";
	}

	function collect(): ReaderSettings {
		const settings: Record<string, Record<string, unknown>> = {};
		for (const group of GROUPS) {
			const values: Record<string, unknown> = {};
			for (const field of group.fields) {
				const value = String(form[group.id][field.key] ?? "").trim();
				if (!value) continue;
				values[field.key] = field.type === "flag" ? value === "on" : field.type === "number" ? Number(value) : value;
			}
			if (group.id === "sleep") {
				if (values.show === "wallpaper" && wallpaper !== null) values.wallpaper = wallpaper;
				if (values.message === "text") values.text = text;
			}
			if (Object.keys(values).length) settings[group.id] = values;
		}
		return settings as ReaderSettings;
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		const id = editing === "new" ? null : editing;
		if (await run(() => profiles.save(id, name.trim(), collect()), "Reader settings saved")) editing = null;
	}

	function remove(id: number) {
		deleting = null;
		if (editing === id) editing = null;
		void run(() => profiles.remove(id));
	}

	function upload() {
		const file = picker?.files?.[0];
		if (picker) picker.value = "";
		if (!file) return;
		const title = file.name.replace(/\.[^.]+$/, "").slice(0, 60) || "Wallpaper";
		void run(async () => {
			const made = await profiles.upload(file, title);
			if (editing !== null && form.sleep?.show === "wallpaper") wallpaper = made.id;
		});
	}

	function discard(id: number) {
		if (wallpaper === id) wallpaper = null;
		void run(() => profiles.discard(id));
	}

	function assigned(device: number) {
		return data?.devices.find((d) => d.id === device) ?? null;
	}

	function label(options: Options, value: string) {
		return options.find((o) => o[0] === value)?.[1] ?? KEEP;
	}

	function usedBy(id: number) {
		return data?.devices.filter((d) => d.profile === id).length ?? 0;
	}

	function summary(profile: Profile) {
		const set = GROUPS.filter((g) => profile.settings[g.id] && Object.keys(profile.settings[g.id] ?? {}).length).map((g) => g.title.toLowerCase());
		return set.length ? set.join(", ") : "nothing set yet";
	}
</script>

{#snippet choice(group: string, key: string, options: Options, title: string)}
	<Select.Root type="single" value={form[group][key]} onValueChange={(v) => (form[group][key] = v)}>
		<Select.Trigger class="w-full" size="sm" aria-label={title}>
			<span class={cn("truncate", !form[group][key] && "text-muted-foreground")}>{label(options, form[group][key])}</span>
		</Select.Trigger>
		<Select.Content>
			<Select.Item value="" label={KEEP}>{KEEP}</Select.Item>
			{#each options as [value, shown] (value)}
				<Select.Item {value} label={shown}>{shown}</Select.Item>
			{/each}
		</Select.Content>
	</Select.Root>
{/snippet}

<section class="space-y-4 rounded-lg border bg-card p-4" aria-label="Reader settings">
	<div class="flex flex-wrap items-start gap-3">
		<div class="min-w-0 flex-1">
			<div class="flex items-center gap-2">
				<SlidersHorizontal class="size-4 text-brand" />
				<h2 class="text-sm font-semibold">Reader settings</h2>
			</div>
			<p class="mt-1 max-w-2xl text-xs text-muted-foreground">
				Sets of KOReader settings, kept here and applied by the plugin at a device's next sync. One set can serve several devices. Whatever a set leaves
				open stays as it is on the device.
			</p>
		</div>
		<Button size="sm" variant="outline" disabled={busy || !data} onclick={() => edit(null)}><Plus />New set</Button>
	</div>

	{#if error}
		<p class="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-[13px] text-destructive" role="alert">{error}</p>
	{/if}

	{#if loadError}
		<p class="text-[13px] text-destructive" role="alert">{loadError}</p>
	{:else if !data}
		<div class="h-16 animate-pulse rounded-md bg-muted"></div>
	{:else}
		{#if data.profiles.length}
			<ul class="divide-y rounded-md border">
				{#each data.profiles as p (p.id)}
					<li class="flex flex-wrap items-center gap-2 px-3 py-2 text-[13px]">
						<div class="min-w-0 flex-1">
							<p class="truncate font-medium">{p.name}</p>
							<p class="truncate text-xs text-muted-foreground">
								Sets {summary(p)} · {usedBy(p.id) ? `used by ${plural(usedBy(p.id), "device")}` : "not used by a device"}
							</p>
						</div>
						{#if deleting === p.id}
							<span class="text-xs">Delete this set?</span>
							<Button size="xs" variant="ghost" onclick={() => (deleting = null)}>Cancel</Button>
							<Button size="xs" variant="destructive" onclick={() => remove(p.id)}>Delete</Button>
						{:else}
							<Button size="xs" variant="outline" disabled={busy} onclick={() => edit(p)}><Pencil />Edit</Button>
							<Button size="icon-xs" variant="ghost" aria-label="Delete {p.name}" title="Delete" disabled={busy} onclick={() => (deleting = p.id)}>
								<Trash />
							</Button>
						{/if}
					</li>
				{/each}
			</ul>
		{:else if editing === null}
			<p class="text-[13px] text-muted-foreground">No sets yet. Make one to choose the sleep screen, the library view and reading defaults from here.</p>
		{/if}

		{#if editing !== null}
			<form class="space-y-5 rounded-md border p-4" onsubmit={save} aria-label="Edit reader settings">
				<div class="grid max-w-sm gap-2">
					<Label for="profile-name">Name</Label>
					<Input id="profile-name" autocomplete="off" placeholder="My Kindle" bind:value={name} />
				</div>

				{#each GROUPS as group (group.id)}
					<fieldset class="space-y-3">
						<legend class="text-[13px] font-semibold">{group.title}</legend>
						<p class="text-xs text-muted-foreground">{group.note}</p>
						<div class="grid gap-x-4 gap-y-3 sm:grid-cols-2 lg:grid-cols-3">
							{#each group.fields as field (field.key)}
								<div class="grid content-start gap-1.5">
									<Label for="profile-{group.id}-{field.key}" class="text-xs">{field.label}</Label>
									{#if field.type === "choice"}
										{@render choice(group.id, field.key, field.options, field.label)}
									{:else if field.type === "flag"}
										{@render choice(group.id, field.key, FLAG, field.label)}
									{:else if field.type === "number"}
										<Input
											id="profile-{group.id}-{field.key}"
											type="number"
											class="h-8"
											min={field.min}
											max={field.max}
											step={field.step ?? 1}
											placeholder={KEEP}
											bind:value={form[group.id][field.key]}
										/>
										<p class="text-[11px] text-muted-foreground">{field.unit}</p>
									{:else}
										<Input id="profile-{group.id}-{field.key}" class="h-8" autocomplete="off" placeholder={field.placeholder} bind:value={form[group.id][field.key]} />
										{#if field.hint}<p class="text-[11px] text-muted-foreground">{field.hint}</p>{/if}
									{/if}
								</div>
							{/each}
						</div>

						{#if group.id === "sleep"}
							{#if form.sleep.message === "text"}
								<div class="grid max-w-xl gap-1.5">
									<Label for="profile-sleep-text" class="text-xs">Text on the sleep screen</Label>
									<Textarea id="profile-sleep-text" rows={2} maxlength={500} bind:value={text} />
								</div>
							{/if}
							{#if form.sleep.show === "wallpaper" || form.sleep.show === "wallpapers"}
								<div class="space-y-2">
									<p class="text-xs font-medium">
										{form.sleep.show === "wallpaper" ? "Choose the wallpaper" : "Your wallpapers, one is picked at random"}
									</p>
									<div class="flex flex-wrap gap-2">
										{#each data.wallpapers as w (w.id)}
											<div class="group relative">
												<button
													type="button"
													class={cn(
														"block h-32 w-24 overflow-hidden rounded-md border bg-muted outline-none focus-visible:ring-2 focus-visible:ring-ring",
														form.sleep.show === "wallpaper" && wallpaper === w.id && "ring-2 ring-brand"
													)}
													title={w.name}
													aria-pressed={form.sleep.show === "wallpaper" ? wallpaper === w.id : undefined}
													disabled={form.sleep.show !== "wallpaper"}
													onclick={() => (wallpaper = w.id)}
												>
													<img src={profiles.picture(w.id)} alt={w.name} class="size-full object-cover" loading="lazy" />
												</button>
												<button
													type="button"
													class="absolute top-1 right-1 rounded-full bg-background/90 p-0.5 opacity-0 shadow outline-none group-hover:opacity-100 focus-visible:opacity-100 focus-visible:ring-2 focus-visible:ring-ring"
													aria-label="Delete wallpaper {w.name}"
													title="Delete wallpaper"
													disabled={busy}
													onclick={() => discard(w.id)}
												>
													<X class="size-3.5" />
												</button>
											</div>
										{/each}
										<button
											type="button"
											class="flex h-32 w-24 flex-col items-center justify-center gap-1 rounded-md border border-dashed text-xs text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
											disabled={busy}
											onclick={() => picker?.click()}
										>
											<ImagePlus class="size-5" />Upload
										</button>
									</div>
									<p class="text-[11px] text-muted-foreground">PNG, JPEG, GIF or WebP, up to 5 MB each. A picture in the screen's shape looks best.</p>
									<input bind:this={picker} type="file" class="hidden" accept="image/png,image/jpeg,image/gif,image/webp" onchange={upload} />
								</div>
							{/if}
						{/if}
					</fieldset>
				{/each}

				<div class="flex gap-2">
					<Button type="submit" size="sm" disabled={busy || !name.trim()}>
						{#if busy}<LoaderCircle class="animate-spin" />{/if}
						Save
					</Button>
					<Button type="button" size="sm" variant="ghost" onclick={() => (editing = null)}>Cancel</Button>
				</div>
			</form>
		{/if}

		{#if readers.length && data.profiles.length}
			<div class="space-y-2">
				<h3 class="text-[13px] font-semibold">Used by</h3>
				<ul class="divide-y rounded-md border">
					{#each readers as d (d.id)}
						{@const link = assigned(d.id)}
						{@const current = data.profiles.find((p) => p.id === link?.profile)}
						<li class="flex flex-wrap items-center gap-3 px-3 py-2 text-[13px]">
							<span class="min-w-0 flex-1 truncate font-medium">{d.name}</span>
							{#if current}
								<span class="text-xs text-muted-foreground">
									{link?.applied === current.updated ? "Applied" : "Waiting for the device's next sync"}
								</span>
							{/if}
							<Select.Root
								type="single"
								value={current ? String(current.id) : ""}
								onValueChange={(v) => run(() => profiles.assign(d.id, v ? Number(v) : null))}
							>
								<Select.Trigger class="w-48" size="sm" aria-label="Reader settings of {d.name}" disabled={busy}>
									<span class={cn("truncate", !current && "text-muted-foreground")}>{current?.name ?? "None"}</span>
								</Select.Trigger>
								<Select.Content>
									<Select.Item value="" label="None">None</Select.Item>
									{#each data.profiles as p (p.id)}
										<Select.Item value={String(p.id)} label={p.name}>{p.name}</Select.Item>
									{/each}
								</Select.Content>
							</Select.Root>
						</li>
					{/each}
				</ul>
			</div>
		{/if}
	{/if}
</section>
