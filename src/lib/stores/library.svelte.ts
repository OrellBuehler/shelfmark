import { goto } from "$app/navigation";
import { toast } from "svelte-sonner";
import {
	api,
	audiobookFileUrl,
	bookFileUrl,
	type AddOutcome,
	type Book,
	type BookPassage,
	type BookPatch,
	type BookStatus,
	type BookSummary,
	type Category,
	type CategoryItem,
	type InsideBook,
	type LibraryInfo,
	type RecentReading,
	type ReadStatus,
	type SavedSearch,
	type Scope,
	type SortField,
	isAudioEntry
} from "#lib/api";
import { sanitizeHtml } from "#lib/components/edit/sanitize";
import { AUDIOBOOK_EXTENSIONS, EBOOK_EXTENSIONS, baseName, errorMessage, pickReadFormat, plural } from "#lib/format";
import { kindle, targets, type KindleTarget } from "#lib/kindle";
import { openLink, saveFile } from "#lib/links";
import { phone } from "#lib/phone";
import { cacheKey, loadPref, savePref, takeLegacyPref } from "#lib/prefs-sync";
import { fileName, platform, type FileRef } from "#lib/platform";
import { session } from "#lib/platform/session.svelte";
import { audible } from "#lib/stores/audible.svelte";
import { audio } from "#lib/stores/audio.svelte";
import { converter } from "#lib/stores/converter.svelte";
import { imports } from "#lib/stores/imports.svelte";
import { downloads, type DownloadTitle } from "#lib/stores/downloads.svelte";
import { player } from "#lib/stores/player.svelte";

function preview(titles: string[]) {
	return titles.slice(0, 3).join(", ") + (titles.length > 3 ? ` and ${titles.length - 3} more` : "");
}

export interface Filter {
	search: string;
	label: string;
}

export type ViewMode = "grid" | "table";
export type Page = "library" | "discover" | "highlights" | "reading" | "devices" | "settings";

function localCountry() {
	try {
		return new Intl.Locale(navigator.language).region?.toLowerCase() ?? "us";
	} catch {
		return "us";
	}
}

const PREFS_KEY = "shelfmark:prefs";
const FINISHED = 0.99;

const FIELD_LABELS: Record<string, string> = {
	authors: "Author",
	author: "Author",
	series: "Series",
	tags: "Tag",
	tag: "Tag",
	publisher: "Publisher",
	publishers: "Publisher",
	languages: "Language",
	formats: "Format",
	rating: "Rating",
	identifiers: "Identifier",
	narrators: "Narrator",
	narrator: "Narrator",
	accounts: "Audible account",
	duration: "Length"
};

const FLAG_LABELS: Record<string, string> = {
	"audio:true": "Has audiobook",
	"audio:false": "No audiobook",
	"ebook:true": "Has ebook",
	"ebook:false": "No ebook",
	"downloaded:true": "Downloaded",
	"downloaded:false": "Not downloaded",
	"status:want": "Want to read",
	"status:reading": "Reading",
	"status:read": "Read",
	"status:none": "No status"
};

export const STATUS_OPTIONS: { value: ReadStatus; label: string }[] = [
	{ value: "want", label: "Want to read" },
	{ value: "reading", label: "Reading" },
	{ value: "read", label: "Read" }
];

const isStatusFilter = (search: string) => search.startsWith("status:");

function labelFor(search: string): string {
	const parts = splitAnd(search);
	if (parts && parts.length > 1) {
		if (parts.length === 2 && parts.includes("audio:true") && parts.includes("ebook:true")) return "Both formats";
		if (parts.length === 2 && parts.includes("audio:true") && parts.includes("downloaded:false")) return "Not downloaded";
		return parts.map(labelFor).join(" + ");
	}
	if (FLAG_LABELS[search]) return FLAG_LABELS[search];
	const m = /^(\w+):(.*)$/.exec(search);
	if (!m) return search;
	let value = m[2].replace(/^"(.*)"$/, "$1").replace(/^=/, "");
	if (m[1] === "identifiers") value = value.replace(/:true$/, "");
	if (m[1] === "rating") value = `${value} ${value === "1" ? "star" : "stars"}`;
	if (m[1] === "duration") value = `${value.replace(/^([<>]=?|=)/, "$1 ")} h`;
	return `${FIELD_LABELS[m[1]] ?? m[1]}: ${value}`;
}

function splitAnd(q: string): string[] | null {
	if (/[()]/.test(q.replace(/"[^"]*"/g, ""))) return null;
	const parts: string[] = [];
	let cur = "";
	for (const t of q.match(/(?:[^\s"]|"[^"]*")+|\s+/g) ?? []) {
		if (/^(or|not)$/i.test(t)) return null;
		if (/^and$/i.test(t)) {
			parts.push(cur.trim());
			cur = "";
		} else cur += t;
	}
	parts.push(cur.trim());
	return parts.filter(Boolean);
}

export function parseQuery(q: string): { filters: Filter[]; text: string } {
	const parts = splitAnd(q);
	if (!parts) return { filters: [], text: q };
	const filters: Filter[] = [];
	const rest: string[] = [];
	for (const p of parts) {
		if (
			/^(authors|series|tags|publisher|languages|formats|rating|narrators):"=[^"]*"$/.test(p) ||
			/^identifiers:\S+:true$/.test(p) ||
			/^(audio|ebook|downloaded):(true|false)$/.test(p) ||
			/^duration:[<>=]\S+$/.test(p) ||
			/^status:(want|reading|read|none)$/.test(p)
		)
			filters.push({ search: p, label: labelFor(p) });
		else rest.push(p);
	}
	return { filters, text: rest.join(" and ") };
}

function defaultPane(px: number) {
	const w = typeof window === "undefined" ? 1400 : Math.max(window.innerWidth, 900);
	return Math.round((px / w) * 1000) / 10;
}

export const paneSizes = { sidebar: 240, details: 330 };

class LibraryState {
	ready = $state(false);
	info = $state<LibraryInfo | null>(null);
	recents = $state.raw<LibraryInfo[]>([]);

	rows = $state.raw<BookSummary[]>([]);
	loaded = $state(false);
	loading = $state(false);
	categories = $state.raw<Category[]>([]);
	progress = $state.raw<Record<string, number>>({});
	recent = $state.raw<RecentReading[]>([]);
	savedSearches = $state.raw<SavedSearch[]>([]);
	totalBooks = $state(0);

	filters = $state.raw<Filter[]>([]);
	text = $state("");
	appliedText = $state("");
	insidePref = $state(false);
	sortBy = $state<SortField>("added");
	descending = $state(true);
	scopePref = $state<Scope>("all");
	audioSource = $derived(audio.hasLocation || audible.hasTitles);
	audiobooksExist = $derived(audio.hasAudio || audible.hasTitles);
	scope = $derived<Scope>(this.audioSource ? this.scopePref : "ebooks");

	inside = $derived(this.insidePref && this.scope !== "audiobooks" && this.text.trim() !== "");

	page = $state<Page>("library");
	discoverCountry = $state(localCountry());

	view = $state<ViewMode>("grid");
	coverSize = $state(160);
	sidebarOpen = $state(true);
	detailsOpen = $state(true);
	filterSheet = $state(false);
	detailsSheet = $state(false);
	sidebarSize = $state(defaultPane(paneSizes.sidebar));
	detailsSize = $state(defaultPane(paneSizes.details));
	category = $state<string | null>(null);
	columnWidths = $state.raw<Record<string, number>>({});

	selected = $state.raw<Set<number>>(new Set());
	cursor = $state<number | null>(null);
	anchor: number | null = null;
	cols = 1;
	scrollTops = { grid: 0, table: 0 };
	scrollTo: ((index: number) => void) | null = null;

	busy = $state(0);
	busyLabel = $state("");

	editOpen = $state(false);
	editId = $state<number | null>(null);
	bulkOpen = $state(false);
	bulkIds = $state.raw<number[]>([]);
	devicesOpen = $state(false);
	kindleOpen = $state(false);
	kindleTargets = $state.raw<KindleTarget[]>([]);
	settingsSection = $state("");
	transferOpen = $state(false);
	transferIds = $state.raw<number[]>([]);
	convertOpen = $state(false);
	convertBook = $state.raw<BookSummary | null>(null);
	deleteOpen = $state(false);
	metaOpen = $state(false);
	metaRunning = false;
	dragging = $state(false);
	searchEl: HTMLInputElement | null = null;
	private pinned = $state<number | null>(null);
	private statusQueues = new Map<number, { tail: Promise<void>; pending: number; saved: BookStatus }>();

	statusFilter = $derived(this.filters.find((f) => isStatusFilter(f.search))?.search.slice("status:".length) ?? null);

	books = $derived.by(() => {
		const status = this.statusFilter;
		return status === null ? this.rows : this.rows.filter((b) => (b.status ?? "none") === status);
	});

	statusCategory = $derived.by<Category | null>(() => {
		const counts: Record<string, number> = { want: 0, reading: 0, read: 0, none: 0 };
		for (const b of this.rows) counts[b.status ?? "none"]++;
		if (counts.none === this.rows.length && !this.statusFilter) return null;
		const items: CategoryItem[] = [...STATUS_OPTIONS, { value: "none", label: "No status" }]
			.filter((o) => counts[o.value] > 0 || o.value === this.statusFilter)
			.map((o) => ({ id: null, name: o.label, count: counts[o.value], search: `status:${o.value}` }));
		return { key: "status", items };
	});

	query = $derived(this.compose(this.filters.filter((f) => !isStatusFilter(f.search))));

	savedQuery = $derived(this.compose(this.filters));

	private compose(filters: Filter[]) {
		const parts = filters.map((f) => f.search);
		const t = this.appliedText.trim();
		if (t) parts.push(/\bor\b/i.test(t) && parts.length ? `(${t})` : t);
		return parts.join(" and ");
	}

	continuing = $derived.by(() => {
		if (this.query || this.statusFilter) return [];
		const byAudio = new Map(this.rows.filter((b) => b.audiobookId !== null).map((b) => [b.audiobookId, b]));
		const byId = new Map(this.rows.map((b) => [b.id, b]));
		const out: { book: BookSummary; audio: boolean; progress: number }[] = [];
		for (const { id, progress } of this.recent) {
			const audio = id < 0;
			const book = audio ? byAudio.get(-id) : byId.get(id);
			if (!book || book.status === "read" || progress <= 0 || progress >= FINISHED) continue;
			if (audio && (this.scope === "ebooks" || book.audio?.state !== "present")) continue;
			if (!audio && this.scope === "audiobooks") continue;
			out.push({ book, audio, progress });
			if (out.length === 5) break;
		}
		return out;
	});

	indexById = $derived(new Map(this.books.map((b, i) => [b.id, i])));

	hiddenSelected = $derived.by(() => {
		const id = this.pinned;
		return id !== null && this.selected.has(id) ? (this.rows.find((b) => b.id === id) ?? null) : null;
	});

	selectedBooks = $derived.by(() => {
		if (!this.selected.size) return [] as BookSummary[];
		const idx = this.indexById;
		const hidden = this.hiddenSelected;
		const out: BookSummary[] = [];
		for (const id of this.selected) {
			const i = idx.get(id);
			if (i !== undefined) out.push(this.books[i]);
			else if (hidden && hidden.id === id) out.push(hidden);
		}
		return out;
	});

	selectedEbooks = $derived(this.selectedBooks.filter((b) => !isAudioEntry(b)));
	selectedIds = $derived(this.selectedEbooks.map((b) => b.id));
	selectedSize = $derived(this.selectedBooks.reduce((a, b) => a + b.size, 0));
	selectedAudiobookIds = $derived([
		...new Set(
			this.selectedBooks
				.filter((b) => b.audio?.state !== "remote")
				.map((b) => b.audiobookId)
				.filter((id): id is number => id !== null)
		)
	]);

	selectedRemote = $derived.by(() => {
		const out = new Map<number, DownloadTitle>();
		for (const b of this.selectedBooks) {
			if (b.audio?.state === "remote" && b.audiobookId !== null && !out.has(b.audiobookId)) out.set(b.audiobookId, { id: b.audiobookId, title: b.title });
		}
		return [...out.values()];
	});

	counts = $derived.by(() => {
		let books = 0;
		let audiobooks = 0;
		let remote = 0;
		for (const b of this.books) {
			if (!isAudioEntry(b)) books++;
			if (b.audio) audiobooks++;
			if (b.audio?.state === "remote") remote++;
		}
		return { books, audiobooks, remote };
	});

	private booksToken = 0;
	private catsToken = 0;
	private debounce: ReturnType<typeof setTimeout> | undefined;
	private loadedPrefs = false;
	private cachedPrefs = false;
	private baseline: Record<string, string> = {};

	loadPrefs() {
		if (this.loadedPrefs) return;
		this.loadedPrefs = true;
		try {
			const raw = localStorage.getItem(cacheKey(PREFS_KEY));
			this.cachedPrefs = raw !== null;
			if (!raw && window.innerWidth < 1200 && !phone.current) this.detailsOpen = false;
			if (!raw && window.innerWidth < 960) this.sidebarOpen = false;
			this.applyPrefs(JSON.parse(raw ?? "{}"));
		} catch {
			/* ignore */
		}
		this.baseline = this.stamp();
		void this.loadServerPrefs();
	}

	private async loadServerPrefs() {
		const remote = await loadPref<Record<string, unknown>>("library");
		const seed = remote && typeof remote === "object" ? remote : this.cachedPrefs ? null : takeLegacyPref<Record<string, unknown>>(PREFS_KEY);
		if (seed && typeof seed === "object") {
			const now = this.stamp();
			const untouched = Object.fromEntries(Object.entries(seed).filter(([k]) => !(k in now) || now[k] === this.baseline[k]));
			const before = `${this.sortBy}|${this.descending}|${this.scopePref}`;
			this.applyPrefs(untouched);
			if (this.info && before !== `${this.sortBy}|${this.descending}|${this.scopePref}`) {
				if (this.loaded) this.normalizeSort();
				this.queryChanged();
			}
		}
		this.savePrefs();
	}

	private applyPrefs(p: Record<string, any>) {
		if (p.view === "grid" || p.view === "table") this.view = p.view;
		if (typeof p.coverSize === "number") this.coverSize = p.coverSize;
		if (typeof p.sidebarOpen === "boolean") this.sidebarOpen = p.sidebarOpen;
		if (typeof p.detailsOpen === "boolean") this.detailsOpen = p.detailsOpen;
		if (typeof p.sidebarSize === "number") this.sidebarSize = p.sidebarSize;
		if (typeof p.detailsSize === "number") this.detailsSize = p.detailsSize;
		if (typeof p.sortBy === "string") this.sortBy = p.sortBy as SortField;
		if (typeof p.descending === "boolean") this.descending = p.descending;
		if (p.scope === "all" || p.scope === "ebooks" || p.scope === "audiobooks") this.scopePref = p.scope;
		if (p.columnWidths && typeof p.columnWidths === "object") this.columnWidths = p.columnWidths;
		if (typeof p.discoverCountry === "string" && /^[a-z]{2}$/.test(p.discoverCountry)) this.discoverCountry = p.discoverCountry;
	}

	private snapshot() {
		return {
			view: this.view,
			coverSize: this.coverSize,
			sidebarOpen: this.sidebarOpen,
			detailsOpen: this.detailsOpen,
			sidebarSize: this.sidebarSize,
			detailsSize: this.detailsSize,
			sortBy: this.sortBy,
			descending: this.descending,
			scope: this.scopePref,
			columnWidths: this.columnWidths,
			discoverCountry: this.discoverCountry
		};
	}

	private stamp() {
		return Object.fromEntries(Object.entries(this.snapshot()).map(([k, v]) => [k, JSON.stringify(v)]));
	}

	savePrefs() {
		const p = this.snapshot();
		try {
			localStorage.setItem(cacheKey(PREFS_KEY), JSON.stringify(p));
		} catch {
			/* ignore */
		}
		savePref("library", p);
	}

	fail(what: string, e: unknown) {
		toast.error(`${what}: ${errorMessage(e)}`);
	}

	async track<T>(label: string, fn: () => Promise<T>): Promise<T> {
		this.busy++;
		this.busyLabel = label;
		try {
			return await fn();
		} finally {
			this.busy--;
		}
	}

	async init() {
		this.loadPrefs();
		if (this.ready) {
			if (this.info) await this.loadProgress();
			return;
		}
		try {
			const [info, recents] = await Promise.all([api.currentLibrary(), platform.caps.switchLibrary ? api.recentLibraries() : []]);
			this.recents = recents;
			this.info = info;
		} catch (e) {
			this.fail("Could not read library", e);
		}
		this.ready = true;
		if (this.info) await this.loadAll();
	}

	async refreshRecents() {
		try {
			this.recents = await api.recentLibraries();
		} catch (e) {
			this.fail("Could not load recent libraries", e);
		}
	}

	private resetView() {
		audio.reset();
		audible.reset();
		downloads.reset();
		converter.reset();
		imports.reset();
		this.rows = [];
		this.categories = [];
		this.category = null;
		this.progress = {};
		this.recent = [];
		this.loaded = false;
		this.filters = [];
		this.text = "";
		this.appliedText = "";
		this.selected = new Set();
		this.cursor = null;
		this.anchor = null;
		this.scrollTops = { grid: 0, table: 0 };
	}

	async openLibrary(path: string, create = false) {
		try {
			const info = await this.track(create ? "Creating library" : "Opening library", () =>
				create ? api.createLibrary(path) : api.openLibrary(path)
			);
			this.resetView();
			this.info = info;
			await Promise.all([this.refreshRecents(), this.loadAll()]);
		} catch (e) {
			this.fail(create ? "Could not create library" : "Could not open library", e);
		}
	}

	async pickAndOpen(create: boolean) {
		const path = await pickFolder(create ? "Choose a folder for the new library" : "Choose a calibre library folder");
		if (path) await this.openLibrary(path, create);
	}

	async loadAll() {
		api.savedSearches().then(
			(s) => (this.savedSearches = s),
			(e) => this.fail("Could not load saved searches", e)
		);
		void converter.load();
		void imports.load();
		await Promise.all([audio.load(), audible.load()]);
		this.normalizeSort();
		await Promise.all([this.loadBooks(), this.loadCategories(), this.loadProgress()]);
	}

	private normalizeSort() {
		if (this.sortBy !== "duration" || (this.audiobooksExist && this.scope !== "ebooks")) return;
		this.sortBy = "added";
		this.descending = true;
	}

	async loadBooks() {
		const token = ++this.booksToken;
		this.loading = true;
		try {
			const books = await api.listBooks({
				search: this.query || null,
				sortBy: this.sortBy,
				descending: this.descending,
				scope: this.scope
			});
			if (token !== this.booksToken) return;
			this.rows = books;
			this.loaded = true;
			if (!this.query && this.info) this.totalBooks = books.length;
			this.pruneSelection();
		} catch (e) {
			if (token === this.booksToken) {
				this.loaded = true;
				this.fail("Could not load books", e);
			}
		} finally {
			if (token === this.booksToken) this.loading = false;
		}
	}

	async loadCategories() {
		const token = ++this.catsToken;
		try {
			const cats = await api.categories(this.query || null, this.scope);
			if (token === this.catsToken) this.categories = cats;
		} catch (e) {
			if (token === this.catsToken) this.fail("Could not load categories", e);
		}
	}

	async loadProgress() {
		try {
			[this.progress, this.recent] = await Promise.all([api.readingProgress(), api.readingRecent()]);
		} catch (e) {
			this.fail("Could not load reading progress", e);
		}
	}

	setProgress(id: number, progress: number) {
		this.progress = { ...this.progress, [id]: progress };
		this.recent = [{ id, progress, updated: new Date().toISOString() }, ...this.recent.filter((r) => r.id !== id)];
	}

	async reload() {
		this.normalizeSort();
		await Promise.all([this.loadBooks(), this.loadCategories(), this.loadProgress()]);
		if (this.info) {
			api.currentLibrary().then(
				(i) => i && (this.info = i),
				() => {}
			);
		}
	}

	private pruneSelection() {
		if (!this.selected.size) return;
		const idx = this.indexById;
		const hidden = this.hiddenSelected?.id;
		const kept = [...this.selected].filter((id) => idx.has(id) || id === hidden);
		if (kept.length !== this.selected.size) this.selected = new Set(kept);
		if (this.cursor !== null && this.cursor >= this.books.length) this.cursor = this.books.length ? this.books.length - 1 : null;
	}

	private resetPosition() {
		this.selected = new Set();
		this.cursor = null;
		this.anchor = null;
		this.scrollTops = { grid: 0, table: 0 };
		this.scrollTo?.(0);
	}

	queryChanged() {
		this.resetPosition();
		void this.loadBooks();
		void this.loadCategories();
	}

	private filtersChanged(before: string) {
		if (this.query === before) this.resetPosition();
		else this.queryChanged();
	}

	setText(v: string) {
		this.text = v;
		clearTimeout(this.debounce);
		if (this.inside) return;
		this.debounce = setTimeout(() => {
			this.appliedText = v;
			this.queryChanged();
		}, 220);
	}

	setInside(on: boolean) {
		if (on === this.insidePref) return;
		clearTimeout(this.debounce);
		this.insidePref = on;
		this.appliedText = on ? "" : this.text;
		this.queryChanged();
	}

	private applyTextNow(v: string) {
		clearTimeout(this.debounce);
		if (!v) this.insidePref = false;
		this.text = v;
		this.appliedText = v;
	}

	clearText() {
		this.applyTextNow("");
		this.queryChanged();
	}

	setScope(scope: Scope) {
		if (scope === this.scopePref) return;
		this.scopePref = scope;
		this.normalizeSort();
		if (scope === "audiobooks" && this.insidePref) this.setInside(false);
		else this.queryChanged();
	}

	setQuery(q: string) {
		const before = this.query;
		const p = parseQuery(q);
		this.filters = p.filters;
		this.insidePref = false;
		this.applyTextNow(p.text);
		this.filtersChanged(before);
	}

	clearAll() {
		const before = this.query;
		this.filters = [];
		this.applyTextNow("");
		this.filtersChanged(before);
	}

	isActive(item: CategoryItem) {
		return this.filters.some((f) => f.search === item.search);
	}

	toggleFilter(item: CategoryItem, additive: boolean) {
		const before = this.query;
		const active = this.isActive(item);
		if (active) this.filters = this.filters.filter((f) => f.search !== item.search);
		else if (additive) {
			const kept = isStatusFilter(item.search) ? this.filters.filter((f) => !isStatusFilter(f.search)) : this.filters;
			this.filters = [...kept, { search: item.search, label: labelFor(item.search) }];
		} else {
			this.filters = [{ search: item.search, label: labelFor(item.search) }];
			this.applyTextNow("");
		}
		this.filtersChanged(before);
	}

	addFilter(search: string) {
		const before = this.query;
		this.filters = [{ search, label: labelFor(search) }];
		this.applyTextNow("");
		this.filtersChanged(before);
	}

	removeFilter(search: string) {
		const before = this.query;
		this.filters = this.filters.filter((f) => f.search !== search);
		this.filtersChanged(before);
	}

	async saveCurrentSearch(name: string) {
		const q = this.savedQuery;
		if (!q || !name.trim()) return;
		const next = [...this.savedSearches.filter((s) => s.name !== name.trim()), { name: name.trim(), query: q }];
		await this.persistSaved(next);
	}

	async deleteSavedSearch(name: string) {
		await this.persistSaved(this.savedSearches.filter((s) => s.name !== name));
	}

	private async persistSaved(next: SavedSearch[]) {
		const prev = this.savedSearches;
		this.savedSearches = next;
		try {
			await api.setSavedSearches(next);
		} catch (e) {
			this.savedSearches = prev;
			this.fail("Could not save searches", e);
		}
	}

	setSort(field: SortField, descending?: boolean) {
		if (descending === undefined) {
			if (this.sortBy === field) descending = !this.descending;
			else descending = field === "added" || field === "published" || field === "modified" || field === "rating" || field === "size" || field === "duration";
		}
		this.sortBy = field;
		this.descending = descending;
		this.resetScroll();
	}

	setDescending(d: boolean) {
		this.descending = d;
		this.resetScroll();
	}

	private resetScroll() {
		this.scrollTops = { grid: 0, table: 0 };
		void this.loadBooks().then(() => this.scrollTo?.(0));
	}

	isSelected(id: number) {
		return this.selected.has(id);
	}

	selectIndex(i: number, mods: { shift?: boolean; toggle?: boolean } = {}) {
		const book = this.books[i];
		if (!book) return;
		if (mods.shift && this.anchor !== null) {
			const [a, b] = this.anchor < i ? [this.anchor, i] : [i, this.anchor];
			const next = new Set(mods.toggle ? this.selected : []);
			for (let k = a; k <= b; k++) next.add(this.books[k].id);
			this.selected = next;
		} else if (mods.toggle) {
			const next = new Set(this.selected);
			if (!next.delete(book.id)) next.add(book.id);
			this.selected = next;
			this.anchor = i;
		} else {
			this.selected = new Set([book.id]);
			this.anchor = i;
		}
		this.cursor = i;
	}

	showDetails(i: number) {
		this.selectIndex(i);
		this.detailsSheet = true;
	}

	closeDetails() {
		this.detailsSheet = false;
		this.clearSelection();
	}

	selectAll() {
		this.selected = new Set(this.books.map((b) => b.id));
	}

	clearSelection() {
		this.selected = new Set();
		this.anchor = null;
	}

	selectContextTarget(id: number) {
		if (this.selected.has(id)) return;
		const i = this.indexById.get(id);
		if (i !== undefined) this.selectIndex(i);
	}

	move(dx: number, dy: number, extend: boolean) {
		const n = this.books.length;
		if (!n) return;
		let i: number;
		if (this.cursor === null || this.cursor >= n) i = 0;
		else i = Math.max(0, Math.min(n - 1, this.cursor + dx + dy * this.cols));
		this.selectIndex(i, { shift: extend });
		this.scrollTo?.(i);
	}

	patchBook(book: Book) {
		const i = this.rows.findIndex((b) => b.id === book.id);
		if (i < 0) return;
		const { comments: _c, uuid: _u, path: _p, files: _f, ...summary } = book;
		const next = this.rows.slice();
		const old = next[i];
		next[i] = { ...summary, kind: old.kind, audiobookId: old.audiobookId, audio: old.audio, pairedBookId: old.pairedBookId };
		this.rows = next;
	}

	private updateRow(id: number, patch: Partial<BookSummary>) {
		const i = this.rows.findIndex((b) => b.id === id);
		if (i < 0) return;
		const next = this.rows.slice();
		next[i] = { ...next[i], ...patch };
		this.rows = next;
		this.pruneSelection();
	}

	private siblings(id: number) {
		const row = this.rows.find((b) => b.id === id);
		if (!row) return [];
		if (row.pairedBookId !== null) return [row.pairedBookId];
		if (row.audiobookId === null) return [];
		return this.rows.filter((b) => b.pairedBookId === row.id).map((b) => b.id);
	}

	private showStatus(id: number, s: BookStatus) {
		const patch = { status: s.status, myRating: s.rating };
		this.updateRow(id, patch);
		for (const other of this.siblings(id)) this.updateRow(other, patch);
	}

	setBookStatus(id: number, patch: { status?: ReadStatus | null; myRating?: number | null }) {
		const row = this.rows.find((b) => b.id === id);
		if (!row) return Promise.resolve();
		if (this.statusFilter !== null && this.selected.has(id)) this.pinned = id;
		const next: BookStatus = {
			status: patch.status === undefined ? (row.status ?? null) : patch.status,
			rating: (patch.myRating === undefined ? row.myRating : patch.myRating) || null
		};
		let queue = this.statusQueues.get(id);
		if (!queue) {
			queue = { tail: Promise.resolve(), pending: 0, saved: { status: row.status ?? null, rating: row.myRating ?? null } };
			this.statusQueues.set(id, queue);
		}
		const q = queue;
		q.pending++;
		this.showStatus(id, next);
		q.tail = q.tail.then(async () => {
			try {
				q.saved = await api.setBookStatus(id, next.status, next.rating);
				if (q.pending === 1) this.showStatus(id, q.saved);
			} catch (e) {
				if (q.pending === 1) {
					this.showStatus(id, q.saved);
					this.fail("Could not update reading status", e);
				}
			} finally {
				if (--q.pending === 0) this.statusQueues.delete(id);
			}
		});
		return q.tail;
	}

	async setRating(id: number, rating: number) {
		try {
			const book = await api.updateBook(id, { rating });
			this.patchBook(book);
			void this.loadCategories();
			return book;
		} catch (e) {
			this.fail("Could not update rating", e);
		}
	}

	readBook(book: BookSummary, format?: string, at?: string) {
		const f = format ?? pickReadFormat(book.formats);
		if (f) void goto(`/reader/${book.id}?format=${encodeURIComponent(f)}`, { state: { at } });
		else if (book.formats.length && !platform.caps.openExternally) saveFile(bookFileUrl(book.id, book.formats[0], true));
		else if (book.formats.length) {
			api.openExternally(book.id, book.formats[0]).then(
				() => toast.info(`Opened ${book.formats[0]} in the system app`),
				(e) => this.fail("Could not open book", e)
			);
		} else toast.error("This book has no files");
	}

	async readPassage(found: InsideBook, passage: BookPassage) {
		try {
			const at = await api.passageCfi(found.book.id, found.format, passage.locator);
			this.readBook(found.book, found.format, at ?? undefined);
		} catch (e) {
			this.fail("Could not open the passage", e);
		}
	}

	openEntry(book: BookSummary) {
		if (!isAudioEntry(book)) this.readBook(book);
		else if (book.audio?.state === "remote") this.openOnAudible(book);
		else this.playAudio(book);
	}

	openSelected() {
		const b = this.selectedBooks[0];
		if (b) this.openEntry(b);
	}

	openOnAudible(book: BookSummary) {
		const asin = book.audio?.asin;
		if (!asin) return toast.error("This title has no Audible ID");
		void openLink(`https://www.audible.com/pd/${encodeURIComponent(asin)}`);
	}

	downloadSelected() {
		void downloads.add(this.selectedRemote);
	}

	downloadAudio(book: BookSummary) {
		if (book.audio?.state !== "remote" || book.audiobookId === null) return;
		void downloads.add([{ id: book.audiobookId, title: book.title }]);
	}

	playAudio(book: BookSummary, startMs?: number) {
		if (book.audiobookId === null || book.audio?.state === "remote") return;
		if (this.detailsSheet) this.closeDetails();
		void player.open(book, startMs);
	}

	openAudioExternally(book: BookSummary) {
		if (book.audiobookId === null || book.audio?.state === "remote") return;
		if (!platform.caps.externalPlayer) return void this.saveAudio(book.audiobookId);
		player.pause();
		api.audioOpen(book.audiobookId).then(
			() => toast.info(`Opened "${book.title}" in your audio player`),
			(e) => this.fail("Could not open audiobook", e)
		);
	}

	private async saveAudio(id: number) {
		try {
			const count = (await api.audiobook(id)).files.filter((f) => f.kind === "audio").length;
			if (!count) return toast.error("This audiobook has no audio files");
			for (let n = 0; n < count; n++) setTimeout(() => saveFile(audiobookFileUrl(id, n)), n * 400);
		} catch (e) {
			this.fail("Could not download audiobook", e);
		}
	}

	openExternally(book: BookSummary) {
		const f = book.formats[0];
		if (!f) return toast.error("This book has no files");
		if (!platform.caps.openExternally) return saveFile(bookFileUrl(book.id, f, true));
		api.openExternally(book.id, f).catch((e) => this.fail("Could not open book", e));
	}

	showInFolder(book: BookSummary) {
		if (isAudioEntry(book)) return this.showAudioInFolder(book);
		api.showInFolder(book.id).catch((e) => this.fail("Could not show in folder", e));
	}

	showAudioInFolder(book: BookSummary) {
		if (book.audiobookId === null || book.audio?.state === "remote") return;
		api.audioShowInFolder(book.audiobookId).catch((e) => this.fail("Could not show in folder", e));
	}

	openTransfer(ids: number[] = this.selectedAudiobookIds) {
		if (!ids.length || !session.isAdmin) return;
		this.transferIds = ids;
		this.transferOpen = true;
	}

	async linkAudio(audiobookId: number, bookId: number) {
		try {
			await api.audioLink(audiobookId, bookId);
			toast.success("Audiobook linked to ebook");
			const wasSelected = this.selectedBooks.some((b) => b.audiobookId === audiobookId);
			await this.reload();
			const merged = this.indexById.get(bookId);
			if (wasSelected && !this.selected.size && merged !== undefined) this.selectIndex(merged);
			return true;
		} catch (e) {
			this.fail("Could not link audiobook", e);
			return false;
		}
	}

	async unlinkAudio(audiobookId: number, bookId: number) {
		try {
			await api.audioUnlink(audiobookId, bookId);
			toast.success("Audiobook unlinked from ebook");
			await this.reload();
			return true;
		} catch (e) {
			this.fail("Could not unlink audiobook", e);
			return false;
		}
	}

	async resetAudioLink(audiobookId: number) {
		try {
			await api.audioResetLink(audiobookId);
			toast.success("Matching is automatic again");
			await this.reload();
			return true;
		} catch (e) {
			this.fail("Could not reset matching", e);
			return false;
		}
	}

	editSelected() {
		if (!session.isAdmin) return;
		const ids = this.selectedIds;
		if (ids.length === 1) {
			this.editId = ids[0];
			this.editOpen = true;
		} else if (ids.length > 1) {
			this.bulkIds = ids;
			this.bulkOpen = true;
		}
	}

	editBook(id: number) {
		this.editId = id;
		this.editOpen = true;
	}

	sendSelected() {
		if (this.selectedIds.length) this.devicesOpen = true;
	}

	openSettings(section = "") {
		if (section) this.settingsSection = section;
		this.page = "settings";
	}

	async sendToKindle(target?: string) {
		const ids = this.selectedIds;
		if (!ids.length) return;
		this.kindleOpen = false;
		try {
			if (!target) {
				const found = targets(await kindle.status());
				if (!found.length) {
					toast.info("Set up your Kindle first", { action: { label: "Open settings", onClick: () => (this.page = "devices") } });
					return;
				}
				if (found.length > 1) {
					this.kindleTargets = found;
					this.kindleOpen = true;
					return;
				}
				target = found[0].target;
			}
			const sent = await kindle.send(ids, target);
			toast.success(`${plural(sent, "book")} queued for your Kindle`);
		} catch (e) {
			toast.error(`Send to Kindle: ${errorMessage(e)}`);
		}
	}

	askConvert(book: BookSummary) {
		if (!converter.can(book)) return;
		if (converter.job) return toast.info("Another PDF is being converted");
		this.convertBook = book;
		this.convertOpen = true;
	}

	async convertToEpub() {
		const book = this.convertBook;
		if (!book) return;
		if (!(await converter.convert(book, book.formats.includes("EPUB")))) return;
		const [spots] = await Promise.all([api.reviewSpots(book.id).catch(() => null), this.reload()]);
		if (!spots) toast.success(`Added an EPUB to "${book.title}"`, { action: { label: "Read", onClick: () => this.readBook(book, "EPUB") } });
		else
			toast.success(`Added an EPUB to "${book.title}"`, {
				description: `${plural(spots, "spot")} may need a correction.`,
				duration: 15000,
				action: { label: "Check", onClick: () => void goto(`/review/${book.id}`) }
			});
	}

	askDelete() {
		if (this.selectedIds.length && session.isAdmin) this.deleteOpen = true;
	}

	async deleteSelected() {
		const ids = this.selectedIds;
		if (!ids.length) return;
		try {
			await this.track("Deleting", () => api.deleteBooks(ids));
			toast.success(`Deleted ${plural(ids.length, "book")}`, { description: "Moved to the library's trash." });
			this.selected = new Set();
			this.anchor = null;
			await this.reload();
		} catch (e) {
			this.fail("Could not delete", e);
		}
	}

	async embedSelected() {
		const ids = this.selectedIds;
		if (!ids.length) return;
		try {
			const n = await this.track("Embedding metadata", () => api.embedMetadata(ids));
			toast.success(`Embedded metadata into ${plural(n, "book")}`);
		} catch (e) {
			this.fail("Could not embed metadata", e);
		}
	}

	askDownloadMetadata() {
		if (this.selectedIds.length && !this.metaRunning && session.isAdmin) this.metaOpen = true;
	}

	async downloadMetadataSelected() {
		const books = this.selectedEbooks;
		if (!books.length || this.metaRunning) return;
		this.metaRunning = true;
		let stop = false;
		let updated = 0;
		const missed: string[] = [];
		const failed: string[] = [];
		const id = toast.loading("Downloading metadata");
		for (const [i, book] of books.entries()) {
			if (stop) break;
			toast.loading(`Downloading metadata ${i + 1} of ${books.length}`, {
				id,
				description: book.title,
				action: { label: "Stop", onClick: () => (stop = true) }
			});
			try {
				const r = await api.bestMetadata(book.id);
				if (!r) {
					missed.push(book.title);
					continue;
				}
				const m = r.metadata;
				const patch: BookPatch = { identifiers: { ...book.identifiers, ...m.identifiers } };
				if (m.title) patch.title = m.title;
				if (m.authors.length) patch.authors = m.authors;
				if (m.series) {
					patch.series = m.series;
					patch.seriesIndex = m.seriesIndex ?? 1;
				}
				if (m.tags.length) patch.tags = m.tags;
				if (m.publisher) patch.publisher = m.publisher;
				if (m.pubdate) patch.pubdate = m.pubdate.slice(0, 10);
				if (m.languages.length) patch.languages = m.languages;
				if (m.comments) patch.comments = sanitizeHtml(m.comments);
				await api.updateBook(book.id, patch);
				if (r.coverUrl) await api.setCoverFromUrl(book.id, r.coverUrl).catch(() => {});
				updated++;
			} catch {
				failed.push(book.title);
			}
		}
		this.metaRunning = false;
		const notes = [];
		if (missed.length) notes.push(`No confident match for ${plural(missed.length, "book")}: ${preview(missed)}`);
		if (failed.length) notes.push(`Failed for ${plural(failed.length, "book")}: ${preview(failed)}`);
		if (stop) notes.push("Stopped early.");
		const done = `Updated metadata for ${plural(updated, "book")}`;
		const opts = { id, description: notes.join(" ") || undefined, action: undefined, duration: notes.length ? 15000 : 4000 };
		if (updated) toast.success(done, opts);
		else toast.warning(done, opts);
		await this.reload();
	}

	async addFiles(files: FileRef[]) {
		if (!session.isAdmin) return;
		const extension = (f: FileRef) => fileName(f).split(".").pop()?.toLowerCase() ?? "";
		const narrated = platform.kind === "web" ? files.filter((f) => f instanceof File && AUDIOBOOK_EXTENSIONS.includes(extension(f))) : [];
		if (narrated.length) {
			imports.offer(narrated as File[]);
			files = files.filter((f) => !narrated.includes(f));
			if (!files.length) return;
		}
		const wanted = files.filter((f) => !fileName(f).includes(".") || EBOOK_EXTENSIONS.includes(extension(f)));
		const skipped = files.length - wanted.length;
		if (!wanted.length) return toast.error("No supported e-book files to add");
		try {
			const label = `Adding ${plural(wanted.length, "file")}`;
			const out = await this.track(label, () =>
				api.addBooks(wanted, (sent, total) => (this.busyLabel = sent < total ? `Uploading ${Math.floor((sent / total) * 100)}%` : label))
			);
			const shown = (o: AddOutcome) => {
				const f = out.length === wanted.length ? wanted[out.indexOf(o)] : undefined;
				return f instanceof File ? f.name : baseName(o.path);
			};
			const ok = out.filter((o) => o.bookId !== null);
			const bad = out.filter((o) => o.error);
			const detail = bad
				.slice(0, 4)
				.map((o) => `${shown(o)}: ${o.error}`)
				.join("\n");
			const more = bad.length > 4 ? `\n and ${bad.length - 4} more` : "";
			if (!ok.length) toast.error(`Could not add ${plural(bad.length, "file")}`, { description: detail + more });
			else if (bad.length) toast.warning(`Added ${ok.length} of ${wanted.length} files`, { description: detail + more });
			else
				toast.success(`Added ${plural(ok.length, "book")}`, {
					description: skipped ? `Skipped ${plural(skipped, "unsupported file")}` : undefined
				});
			await this.reload();
			if (ok.length) {
				const first = this.indexById.get(ok[0].bookId!);
				if (first !== undefined && ok.length === 1) this.selectIndex(first);
			}
		} catch (e) {
			this.fail("Could not add books", e);
		}
	}

	async pickAndAdd() {
		if (!session.isAdmin) return;
		try {
			const picked = await platform.pickFiles({
				multiple: true,
				title: "Add books",
				filters: [{ name: "Books", extensions: imports.status.available ? [...EBOOK_EXTENSIONS, ...AUDIOBOOK_EXTENSIONS] : EBOOK_EXTENSIONS }]
			});
			if (picked.length) await this.addFiles(picked);
		} catch (e) {
			this.fail("Could not open file picker", e);
		}
	}
}

export async function pickFile(title: string, extensions: string[]): Promise<FileRef | null> {
	try {
		const [file] = await platform.pickFiles({ title, filters: [{ name: "JSON", extensions }] });
		return file ?? null;
	} catch (e) {
		toast.error(`Could not open file picker: ${errorMessage(e)}`);
		return null;
	}
}

export async function pickFolder(title: string): Promise<string | null> {
	try {
		return await platform.pickFolder({ title });
	} catch (e) {
		toast.error(`Could not open folder picker: ${errorMessage(e)}`);
		return null;
	}
}

export const lib = new LibraryState();
audio.onChanged = () => lib.reload();
downloads.openSettings = () => lib.openSettings("audible");
imports.onChanged = async (id) => {
	await audio.refresh();
	const row = lib.books.findIndex((b) => b.audiobookId === id);
	if (row >= 0) lib.selectIndex(row);
};
