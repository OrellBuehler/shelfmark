import type { BookId } from "#lib/api";
import type { DeviceLook, Look, ScreenKind, Shelf, ShelfFile } from "#lib/look";
import type { ReaderSettings, Wallpaper } from "#lib/profiles";

export interface Screen {
	width: number;
	height: number;
	scale: number;
	color: boolean;
}

export const GENERIC: Screen = { width: 1236, height: 1648, scale: 2.06, color: false };

export function screenOf(facts: DeviceLook | null): Screen {
	const found = facts?.look?.screen;
	return found && found.width > 0 && found.height > 0 && found.scale > 0 ? found : GENERIC;
}

export function approximatedFont(name: string | null | undefined): string | null {
	const wanted = String(name ?? "").trim().toLowerCase();
	if (!wanted || wanted === "noto serif" || wanted === "noto sans") return null;
	return /sans|mono|arial|helvetica|verdana|tahoma|roboto|ubuntu|futura|gill|atkinson|dyslexic|lexend|inter|fira|courier|consol/.test(wanted)
		? "Noto Sans"
		: "Noto Serif";
}

export function drawnFont(name: string) {
	return approximatedFont(name) ?? (name.trim().toLowerCase() === "noto sans" ? "Noto Sans" : "Noto Serif");
}

export function effective(look: Look | null | undefined, settings: ReaderSettings) {
	const now = look?.settings;
	const show = settings.sleep?.show ?? now?.sleep?.show ?? "keep";
	const margin = settings.reading?.margin;
	const held = now?.reading?.margin ?? 10;
	const fit = settings.sleep?.fit ?? now?.sleep?.fit ?? "fit";
	const around = now?.sleep?.show === "keep" ? (look?.sleep?.around ?? "none") : "none";
	return {
		sleep: {
			show,
			wallpaper: settings.sleep?.wallpaper ?? now?.sleep?.wallpaper ?? null,
			background: show === "keep" ? around : (settings.sleep?.background ?? now?.sleep?.background ?? "black"),
			fit,
			limit: settings.sleep?.fit ? null : (look?.sleep?.stretch ?? null),
			container: look?.sleep?.container ?? "box",
			position: look?.sleep?.position ?? 50,
			alpha: look?.sleep?.alpha ?? 100
		},
		library: {
			flat: settings.library?.flat ?? now?.library?.flat ?? false,
			sort: settings.library?.sort ?? now?.library?.sort ?? "strcoll",
			reverse: settings.library?.reverse ?? now?.library?.reverse ?? false,
			view: settings.library?.view ?? now?.library?.view ?? "list_image_meta"
		},
		reading: {
			font: String(settings.reading?.font || now?.reading?.font || "Noto Serif"),
			size: Number(settings.reading?.size ?? now?.reading?.size ?? 22),
			spacing: Number(settings.reading?.spacing ?? now?.reading?.spacing ?? 100),
			sides: Number(margin ?? held),
			ends: Number(margin ?? (held === 10 ? 15 : held)),
			night: settings.reading?.night ?? now?.reading?.night ?? false,
			clock12: settings.reading?.clock12 ?? now?.reading?.clock12 ?? false
		},
		files: {
			folders: settings.files?.folders ?? now?.files?.folders ?? "none",
			was: now?.files?.folders ?? "none",
			moved: settings.files?.folders !== undefined && settings.files.folders !== (now?.files?.folders ?? "none"),
			collections: settings.files?.collections ?? now?.files?.collections ?? "none"
		}
	};
}

export type Effective = ReturnType<typeof effective>;

export interface Item extends ShelfFile {
	dirs: string[];
	base: string;
}

export interface Entry {
	kind: "up" | "folder" | "file";
	key: string;
	name: string;
	item?: Item;
	folders: number;
	files: number;
	modified: number;
	current: boolean;
	starred: boolean;
}

export const EXAMPLES: Shelf = {
	more: false,
	files: [
		["Alice's Adventures in Wonderland", "Lewis Carroll", "Alice", 1],
		["Through the Looking-Glass", "Lewis Carroll", "Alice", 2],
		["A Study in Scarlet", "Arthur Conan Doyle", "Sherlock Holmes", 1],
		["The Sign of the Four", "Arthur Conan Doyle", "Sherlock Holmes", 2],
		["Pride and Prejudice", "Jane Austen", null, null],
		["Emma", "Jane Austen", null, null],
		["Moby Dick", "Herman Melville", null, null],
		["Frankenstein", "Mary Shelley", null, null],
		["Dracula", "Bram Stoker", null, null],
		["Treasure Island", "Robert Louis Stevenson", null, null],
		["The Picture of Dorian Gray", "Oscar Wilde", null, null],
		["The Wonderful Wizard of Oz", "L. Frank Baum", "Oz", 1]
	].map(([title, authors, series, seriesIndex], n) => ({
		path: `${title} - ${authors} (${n + 1}).epub`,
		size: 180000 + ((n * 7919) % 23) * 21000,
		modified: 1760000000 + ((n * 5) % 12) * 86400,
		title: title as string,
		authors: authors as string,
		series: series as string | null,
		seriesIndex: seriesIndex as number | null,
		tags: ["Classic"],
		bookId: null,
		sent: true,
		fraction: n === 0 ? 0.13 : n === 4 ? 1 : null,
		status: n === 0 ? "reading" : n === 4 ? "complete" : null
	}))
};

const encoder = new TextEncoder();

export function safeName(name: string) {
	let out = name.replace(/[\u0000-\u001f\u007f/\\:*?"<>|]/g, "_").replace(/^[\s.]+|[\s.]+$/g, "");
	if (encoder.encode(out).length > 80) {
		let cut = "";
		let size = 0;
		for (const char of out) {
			size += encoder.encode(char).length;
			if (size > 80) break;
			cut += char;
		}
		out = cut.replace(/[\s.]+$/g, "");
	}
	if (!out) return "Unknown";
	return out.replace(/\.sdr$/i, "_sdr");
}

export function extension(name: string) {
	const dot = name.lastIndexOf(".");
	return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
}

export function stem(name: string) {
	const dot = name.lastIndexOf(".");
	return dot > 0 ? name.slice(0, dot) : name;
}

export function titleOf(item: Item) {
	return item.title || stem(item.base);
}

export function opened(item: ShelfFile) {
	return item.fraction !== null || item.status !== null;
}

function arranged(item: ShelfFile, layout: string) {
	const author = item.authors?.split(", ")[0];
	const dirs: string[] = [];
	if (author && (layout === "author" || layout === "author_series")) dirs.push(safeName(author));
	if (item.series && (layout === "series" || layout === "author_series")) dirs.push(safeName(item.series));
	return dirs;
}

function downloads(item: Item, layout: string) {
	const at = item.dirs.indexOf("Shelfmark");
	if (at >= 0) return item.dirs.slice(0, at + 1);
	const made = arranged(item, layout);
	const kept = item.dirs.length - made.length;
	return kept >= 0 && made.every((name, i) => name.toLowerCase() === item.dirs[kept + i].toLowerCase()) ? item.dirs.slice(0, kept) : item.dirs;
}

function placed(files: ShelfFile[], eff: Effective): Item[] {
	const items = files.map((f) => {
		const dirs = f.path.split("/");
		const base = dirs.pop() ?? "";
		return { ...f, base, dirs };
	});
	if (!eff.files.moved) return items;
	const spelled = new Map<string, string>();
	const merge = (dirs: string[]) => {
		let above = "";
		return dirs.map((dir) => {
			const key = `${above}/${dir.toLowerCase()}`;
			const kept = spelled.get(key) ?? dir;
			spelled.set(key, kept);
			above = key;
			return kept;
		});
	};
	for (const item of items) if (!item.sent) merge(item.dirs);
	return items.map((item) => (item.sent ? { ...item, dirs: merge([...downloads(item, eff.files.was), ...arranged(item, eff.files.folders)]) } : item));
}

function inFolder(items: Item[], title: string | null | undefined) {
	const dirs = title && title !== "Home" ? title.split("/").filter(Boolean) : [];
	const inside = dirs.length ? items.filter((item) => dirs.every((dir, i) => item.dirs[i] === dir)) : [];
	if (!inside.length) return { folder: "", items };
	return { folder: dirs.join("/"), items: inside.map((item) => ({ ...item, dirs: item.dirs.slice(dirs.length) })) };
}

export function compareText(a: string, b: string) {
	const x = Array.from(a);
	const y = Array.from(b);
	for (let i = 0; i < x.length && i < y.length; i++) {
		const d = x[i].codePointAt(0)! - y[i].codePointAt(0)!;
		if (d) return d;
	}
	return x.length - y.length;
}

export function compareLetters(a: string, b: string) {
	return compareText(a.toLowerCase(), b.toLowerCase());
}

export function compareNatural(a: string, b: string) {
	const x = a.match(/\d+|\D+/g) ?? [];
	const y = b.match(/\d+|\D+/g) ?? [];
	for (let i = 0; i < x.length && i < y.length; i++) {
		const nx = /^\d/.test(x[i]);
		const ny = /^\d/.test(y[i]);
		if (nx !== ny) return nx ? 1 : -1;
		const d = nx ? Number(x[i]) - Number(y[i]) || compareText(x[i], y[i]) : compareText(x[i], y[i]);
		if (d) return d;
	}
	return x.length - y.length;
}

const byName = (a: Entry, b: Entry) => compareLetters(a.name, b.name);

function missingLast<T>(a: T | null | undefined, b: T | null | undefined, by: (a: T, b: T) => number) {
	if (a === null || a === undefined || a === "") return b === null || b === undefined || b === "" ? 0 : 1;
	if (b === null || b === undefined || b === "") return -1;
	return by(a, b);
}

function done(item: ShelfFile) {
	return item.status === "complete" ? 1 : Math.round((item.fraction ?? 0) * 100) / 100;
}

function byProgress(unopenedFirst: boolean) {
	return (a: Entry, b: Entry) => {
		const x = opened(a.item!);
		const y = opened(b.item!);
		if (x !== y) return (x ? 1 : -1) * (unopenedFirst ? 1 : -1);
		return (x ? done(a.item!) - done(b.item!) : 0) || byName(a, b);
	};
}

function sorter(sort: string): (a: Entry, b: Entry) => number {
	const title = (a: Entry, b: Entry) => compareLetters(titleOf(a.item!), titleOf(b.item!));
	switch (sort) {
		case "natural":
			return (a, b) => compareNatural(a.name, b.name);
		case "access":
			return (a, b) =>
				Number(b.current) - Number(a.current) ||
				Number(!!b.item && opened(b.item)) - Number(!!a.item && opened(a.item)) ||
				b.modified - a.modified;
		case "date":
			return (a, b) => b.modified - a.modified;
		case "size":
			return (a, b) => a.item!.size - b.item!.size || byName(a, b);
		case "type":
			return (a, b) => compareLetters(extension(a.name), extension(b.name)) || byName(a, b);
		case "title":
			return (a, b) => title(a, b) || byName(a, b);
		case "authors":
			return (a, b) => missingLast(a.item!.authors, b.item!.authors, compareLetters) || title(a, b);
		case "series":
			return (a, b) =>
				missingLast(a.item!.series, b.item!.series, compareLetters) ||
				missingLast(a.item!.seriesIndex, b.item!.seriesIndex, (x, y) => x - y) ||
				title(a, b);
		case "percent_unopened_first":
			return byProgress(true);
		case "percent_unopened_last":
			return byProgress(false);
		default:
			return byName;
	}
}

export function browse(shelf: Shelf | null, eff: Effective, look: Look | null | undefined) {
	const { folder, items } = inFolder(placed(shelf?.files ?? [], eff), look?.browser?.title);
	const marked = new Set(shelved(shelf, eff.files.collections).flatMap((c) => c.paths));
	const file = (item: Item): Entry => ({
		kind: "file",
		key: item.path,
		name: item.base,
		item,
		folders: 0,
		files: 0,
		modified: item.modified,
		current: look?.book?.id !== null && look?.book?.id === item.bookId,
		starred: marked.has(item.path)
	});
	const compare = sorter(eff.library.sort);
	const turned = (by: (a: Entry, b: Entry) => number) => (eff.library.reverse ? (a: Entry, b: Entry) => by(b, a) : by);

	let folders: Entry[] = [];
	let shown: Entry[];
	if (eff.library.flat) shown = items.map(file);
	else {
		shown = items.filter((i) => !i.dirs.length).map(file);
		const found = new Map<string, { modified: number; files: number; folders: Set<string> }>();
		for (const item of items) {
			if (!item.dirs.length) continue;
			const [name, below] = item.dirs;
			const folder = found.get(name) ?? { modified: 0, files: 0, folders: new Set<string>() };
			folder.modified = Math.max(folder.modified, item.modified);
			if (below === undefined) folder.files++;
			else folder.folders.add(below);
			found.set(name, folder);
		}
		folders = [...found].map(([name, f]) => ({
			kind: "folder",
			key: `${name}/`,
			name,
			folders: f.folders.size,
			files: f.files,
			modified: f.modified,
			current: false,
			starred: false
		}));
	}
	const timed = ["strcoll", "natural", "access", "date"].includes(eff.library.sort);
	folders.sort(timed ? turned(compare) : byName);
	shown.sort(turned(compare));
	const mixed = look?.browser?.mixed && timed;
	const listed = mixed ? [...folders, ...shown].sort(turned(compare)) : [...folders, ...shown];
	const up: Entry = { kind: "up", key: "..", name: "..", folders: 0, files: 0, modified: 0, current: false, starred: false };
	return { subtitle: folder || "Home", entries: [up, ...listed] };
}

function shelved(shelf: Shelf | null, mode: string) {
	if (mode === "none" || !shelf) return [];
	const groups = new Map<string, { series: ShelfFile[]; tags: ShelfFile[] }>();
	const add = (kind: "series" | "tags", raw: string, file: ShelfFile) => {
		const name = raw.trim();
		if (!name || name.toLowerCase() === "favorites") return;
		const group = groups.get(name) ?? { series: [], tags: [] };
		groups.set(name, group);
		group[kind].push(file);
	};
	for (const file of shelf.files) {
		if (file.bookId === null) continue;
		if ((mode === "series" || mode === "both") && file.series) add("series", file.series, file);
		if (mode === "tags" || mode === "both") for (const tag of file.tags) add("tags", tag, file);
	}
	const found: { name: string; paths: string[] }[] = [];
	for (const name of [...groups.keys()].sort(compareText)) {
		const paths = new Set<string>();
		for (const list of [groups.get(name)!.series, groups.get(name)!.tags]) {
			if (new Set(list.map((f) => f.bookId ?? f.path)).size >= 2) for (const file of list) paths.add(file.path);
		}
		if (paths.size) found.push({ name, paths: [...paths] });
	}
	return found;
}

export function collections(shelf: Shelf | null, eff: Effective) {
	return [{ name: "Favorites", count: 0 }, ...shelved(shelf, eff.files.collections).map((c) => ({ name: c.name, count: c.paths.length }))];
}

export function bytes(size: number) {
	if (size > 1e9) return `${(size / 1e9).toFixed(1)} GB`;
	if (size > 1e6) return `${(size / 1e6).toFixed(1)} MB`;
	if (size > 1e3) return `${(size / 1e3).toFixed(1)} kB`;
	return `${size} B`;
}

const two = (n: number) => String(n).padStart(2, "0");

export function clock(date: Date, clock12: boolean) {
	if (!clock12) return `${date.getHours()}:${two(date.getMinutes())}`;
	return `${date.getHours() % 12 || 12}:${two(date.getMinutes())} ${date.getHours() < 12 ? "AM" : "PM"}`;
}

export function stamp(seconds: number, clock12: boolean) {
	const d = new Date(seconds * 1000);
	const time = clock12 ? clock(d, true) : `${two(d.getHours())}:${two(d.getMinutes())}`;
	return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())} ${time}`;
}

export const percent = (fraction: number) => `${Math.floor(fraction * 100 + 1e-6)}\u202f%`;

export function mandatory(entry: Entry, sort: string, clock12: boolean) {
	const item = entry.item;
	if (!item) return "";
	if (sort === "access" || sort === "date") return stamp(item.modified, clock12);
	if (sort.startsWith("percent_")) return opened(item) ? percent(done(item)) : "–";
	return bytes(item.size);
}

export function progressLine(item: ShelfFile, pages: number | null) {
	const state =
		item.status === "complete" ? "Finished" : item.status === "abandoned" ? "On hold" : item.fraction !== null ? percent(item.fraction).replace("\u202f", " ") : "";
	if (!pages) return state;
	if (!state) return `${pages} pages`;
	return item.status === "complete" || item.status === "abandoned" ? `${state} – ${pages} pages` : `${state} of ${pages} pages`;
}

export function expand(text: string, look: Look | null | undefined) {
	const book = look?.book;
	const known: Record<string, string | number | null | undefined> = {
		T: book?.title,
		A: book?.authors,
		S: book?.series,
		t: book?.pages,
		c: book?.page,
		p: book?.fraction === null || book?.fraction === undefined ? null : Math.round(book.fraction * 100)
	};
	return text.replace(/%([TASctp])/g, (_, key: string) => String(known[key] ?? "N/A"));
}

export function highlightText(highlight: DeviceLook["highlight"]) {
	if (!highlight?.text) return null;
	let text = highlight.text;
	const raw = encoder.encode(text);
	if (raw.length > 400) text = `${new TextDecoder().decode(raw.slice(0, 400)).replace(/\ufffd+$/, "")}…`;
	const from = [highlight.title, highlight.author].filter(Boolean).join(", ");
	return `“${text}”${from ? `\n— ${from}` : ""}`.replace(/%([a-zA-Z])/g, "% $1");
}

export function message(facts: DeviceLook | null, settings: ReaderSettings) {
	const look = facts?.look;
	const now = look?.settings?.sleep;
	const current = () => {
		if (look?.sleep) return look.sleep.message;
		if (now?.message === "none") return null;
		if (now?.message === "highlight") return highlightText(facts?.highlight ?? null);
		if (now?.message === "text" && now.text) return expand(now.text, look);
		return "Sleeping";
	};
	switch (settings.sleep?.message) {
		case "none":
			return null;
		case "text": {
			const text = settings.sleep.text ?? now?.text;
			return text ? expand(text, look) : current();
		}
		case "highlight":
			return highlightText(facts?.highlight ?? null) ?? current();
		default:
			return current();
	}
}

export type Picture =
	| { kind: "cover"; id: BookId; title: string; author: string }
	| { kind: "wallpaper"; id: number }
	| { kind: "capture"; screen: ScreenKind };

export function lastScreen(facts: DeviceLook | null) {
	const found = (["page", "browser"] as const)
		.filter((kind) => facts?.screens[kind])
		.sort((a, b) => facts!.screens[b]!.at - facts!.screens[a]!.at);
	return { capture: found[0] ?? null, live: facts?.look?.book ? ("page" as const) : ("browser" as const) };
}

export function sleepParts(facts: DeviceLook | null, settings: ReaderSettings, wallpapers: Wallpaper[], pick: number) {
	const eff = effective(facts?.look, settings);
	const { show } = eff.sleep;
	const book = facts?.look?.book;
	let picture: Picture | null = null;
	let note = "";
	if (show === "cover") {
		if (book && book.id !== null) picture = { kind: "cover", id: book.id, title: book.title, author: book.authors };
		else if (book) note = `The cover of “${book.title}”. It is not in your library, so it cannot be drawn here.`;
		else note = "The cover of the book open on the device. With none, KOReader shows its own picture.";
	} else if (show === "wallpaper") {
		const id = eff.sleep.wallpaper;
		if (id !== null) picture = { kind: "wallpaper", id };
		else note = "Choose a wallpaper.";
	} else if (show === "wallpapers") {
		if (wallpapers.length) picture = { kind: "wallpaper", id: wallpapers[Math.floor(pick * wallpapers.length)].id };
		else note = "Upload a wallpaper.";
	} else if (show === "progress" || show === "status") {
		if (facts?.screens[show]) picture = { kind: "capture", screen: show };
		else
			note =
				show === "progress"
					? "KOReader draws your reading statistics here. A picture of it comes with a sync while a book is open."
					: "KOReader draws the status of the open book here. A picture of it comes with a sync while a book is open.";
	} else if (show === "own") {
		if (facts?.screens.sleep) picture = { kind: "capture", screen: "sleep" };
		else note = "The device shows its own picture here.";
	}
	const under = eff.sleep.background === "none" && (show === "keep" || (!!picture && picture.kind !== "capture"));
	const sleeping = facts?.look?.sleep;
	const silent = sleeping ? sleeping.message === null : facts?.look?.settings?.sleep?.message === "none";
	const worded = picture?.kind === "capture" && picture.screen === "sleep" && !silent;
	const text = message(facts, settings);
	let unsaid = "";
	if (worded && settings.sleep?.message !== undefined && text !== sleeping?.message)
		unsaid = text
			? "The picture from the device shows its current message. The new one is not drawn on it."
			: "The picture from the device still shows its message. With this set the device shows none.";
	return {
		picture,
		note,
		unsaid,
		under: under ? lastScreen(facts) : null,
		background: eff.sleep.background,
		stretch: eff.sleep.fit === "stretch",
		limit: eff.sleep.limit,
		message: text && !worded ? { text, container: eff.sleep.container, position: eff.sleep.position, alpha: eff.sleep.alpha } : null
	};
}

export function screenNotes(parts: ReturnType<typeof sleepParts>, missing: boolean) {
	const picture = parts.picture;
	let lost = "";
	if (missing && picture)
		lost = picture.kind === "cover" ? `“${picture.title}” has no cover in your library, so it cannot be drawn here.` : "This picture could not be loaded.";
	return [lost || parts.note, parts.unsaid].filter(Boolean);
}
