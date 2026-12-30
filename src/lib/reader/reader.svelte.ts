import {
	api,
	bookFileUrl,
	type Annotation,
	type BookId,
	type ReadAt,
	type ReadStatus
} from "#lib/api";
import { openLink, saveFile } from "#lib/links";
import { platform } from "#lib/platform";
import type {
	FoliateBook,
	RelocateDetail,
	SearchHit,
	TocItem,
	View
} from "foliate-js/view.js";
import { ReadingClock } from "./clock";
import { lockBook } from "./lockdown";
import { ignoreMarks, PageStart } from "./page-start";
import { prefs, type Prefs, type ThemeName } from "./prefs.svelte";
import * as sync from "./sync";
import { buildCss, colorValue, palettes, type Palette } from "./themes";

export type PanelTab = "toc" | "search" | "notes";
export type ErrorKind = "missing" | "unsupported" | "failed";

export interface Place {
	fraction: number;
	chapter: string;
	tocHref: string | null;
	minutesLeft: number | null;
	chapterMinutesLeft: number | null;
	page: { current: number; total: number } | null;
}

export interface Box {
	left: number;
	top: number;
	width: number;
	height: number;
}

export interface Selection {
	cfi: string;
	text: string;
	index: number;
	chapter: string;
	box: Box;
	bottom: number;
}

export interface Resumed {
	from: string | null;
	back: Spot | null;
	fresh: boolean;
}

type Spot = Pick<ReadAt, "format" | "cfi" | "fraction">;

export interface SearchGroup {
	label: string;
	hits: SearchHit[];
}

const MAX_SEARCH_HITS = 500;
const NOTICE_MS = 12_000;
const THE_END = 0.999;
const SAME_TIME_MS = 5000;
const CHECK_MS = 5000;
const IDLE_MS = 120_000;
const FOUND = "found";
const EXTENSIONS: Record<string, string> = {
	EPUB: "epub",
	KEPUB: "epub",
	MOBI: "mobi",
	AZW: "azw",
	AZW3: "azw3",
	PDF: "pdf",
	CBZ: "cbz",
	FB2: "fb2",
	FBZ: "fbz"
};

function textOf(value: unknown): string {
	if (!value) return "";
	if (typeof value === "string") return value;
	if (Array.isArray(value)) return value.map(textOf).filter(Boolean).join(", ");
	if (typeof value === "object") {
		const o = value as Record<string, unknown>;
		if ("name" in o) return textOf(o.name);
		const first = Object.values(o)[0];
		return textOf(first);
	}
	return "";
}

export class Reader {
	status = $state<"loading" | "ready" | "error">("loading");
	errorKind = $state<ErrorKind>("failed");
	errorMessage = $state("");
	title = $state("");
	author = $state("");
	toc = $state.raw<TocItem[]>([]);
	place = $state<Place | null>(null);
	fixed = $state(false);
	canSearch = $state(true);
	hasText = $state(true);
	annotations = $state<Annotation[]>([]);
	selection = $state<Selection | null>(null);
	editor = $state<{ id: string; box: Box } | null>(null);
	lightbox = $state<string | null>(null);
	jumpBack = $state(false);
	resumed = $state<Resumed | null>(null);
	finished = $state(false);
	rating = $state(0);
	chromeVisible = $state(true);
	chromeHeld = $state(false);
	panel = $state<PanelTab | null>(null);
	appearanceOpen = $state(false);
	fullscreen = $state(false);
	sectionFractions = $state.raw<number[]>([]);
	search = $state({
		query: "",
		running: false,
		progress: 0,
		done: false,
		total: 0,
		active: -1,
		groups: [] as SearchGroup[]
	});

	bookmarkHere = $derived.by(() => {
		void this.place;
		return this.annotations.find((a) => a.kind === "bookmark" && this.#isHere(a.position)) ?? null;
	});
	searchHits = $derived(this.search.groups.flatMap((g) => g.hits));

	view: View | null = null;
	#host: HTMLElement | null = null;
	#prefs: Prefs | null = null;
	#theme: ThemeName = "light";
	#palette: Palette = palettes.light;
	#ready = false;
	#destroyed = false;
	#loadedPosition: string | null = null;
	#reason = "";
	#following = false;
	#checking = false;
	#unsaved = false;
	#activeAt = Date.now();
	#followed: ReadAt | null = null;
	#visit: string | null = null;
	#readStatus: ReadStatus | null | undefined;
	#clock = new ReadingClock((span) => this.#onRead(span));
	#resumedTimer: ReturnType<typeof setTimeout> | undefined;
	#chromeTimer: ReturnType<typeof setTimeout> | undefined;
	#clickTimer: ReturnType<typeof setTimeout> | undefined;
	#jumpTimer: ReturnType<typeof setTimeout> | undefined;
	#annotationClicked = false;
	#dismissed = false;
	#searchRun = 0;
	#searchTimer: ReturnType<typeof setTimeout> | undefined;
	#wheelLock = false;
	#indexCache = new Map<string, number>();
	#cfi: typeof import("foliate-js/epubcfi.js") | null = null;
	#Overlayer: typeof import("foliate-js/overlayer.js").Overlayer | null = null;
	#start: PageStart | null = null;

	format = $state("");

	constructor(
		readonly id: BookId,
		format: string | null,
		readonly src: string | null,
		readonly at: string | null = null
	) {
		this.format = format ?? "";
	}

	async #pickFormat() {
		try {
			const book = await api.getBook(this.id);
			const formats = book.files.map((f) => f.format.toUpperCase());
			const order = ["EPUB", "KEPUB", "AZW3", "MOBI", "FB2", "FBZ", "PDF", "CBZ"];
			return order.find((f) => formats.includes(f)) ?? formats[0] ?? "EPUB";
		} catch {
			return "EPUB";
		}
	}

	async open(host: HTMLElement) {
		this.#host = host;
		try {
			const [, overlayer, cfi] = await Promise.all([
				import("foliate-js/view.js"),
				import("foliate-js/overlayer.js"),
				import("foliate-js/epubcfi.js")
			]);
			this.#Overlayer = overlayer.Overlayer;
			this.#cfi = cfi;

			if (!this.format) this.format = await this.#pickFormat();
			const meta = api.getBook(this.id).catch(() => null);
			const file = await this.#fetchFile();
			if (this.#destroyed) return;

			const view = document.createElement("foliate-view") as View;
			view.setAttribute("autohide-cursor", "");
			view.style.cssText = "display:block;width:100%;height:100%;box-sizing:border-box";
			host.append(view);
			this.view = view;
			this.#listen(view);

			const { makeBook } = await import("foliate-js/view.js");
			const book = await makeBook(file);
			lockBook(book);
			if (["PDF", "CBZ"].includes(this.format.toUpperCase()))
				book.rendition = { ...book.rendition, spread: "none" };
			await view.open(book);
			if (this.#destroyed) return;
			view.renderer.addEventListener(
				"relocate",
				(e) => (this.#reason = (e as CustomEvent<{ reason?: string }>).detail.reason ?? ""),
				{ capture: true }
			);

			this.fixed = view.isFixedLayout;
			ignoreMarks(view, cfi);
			if (!this.fixed) this.#start = new PageStart(view);
			this.hasText = !["PDF", "CBZ"].includes(this.format.toUpperCase());
			this.canSearch = book.sections.some((s) => s.createDocument);
			this.toc = book.toc ?? [];
			this.sectionFractions = view.getSectionFractions();

			const info = await meta;
			this.title = info?.title || textOf(book.metadata?.title) || this.src?.split("/").pop() || "";
			this.author = info?.authors.join(", ") || textOf(book.metadata?.author);
			this.#guardResources(book);

			if (!this.fixed) view.renderer.setAttribute("margin", "52px");
			if (!matchMedia("(prefers-reduced-motion: reduce)").matches)
				view.renderer.setAttribute("animated", "");
			this.#apply();

			const [reads, annotations, read] = await Promise.all([
				sync.positions(this.id).catch(orElse<ReadAt[]>([])),
				sync.annotations(this.id).catch(orElse<Annotation[]>([])),
				api.bookStatus(this.id).catch(orElse(null))
			]);
			if (this.#destroyed) return;
			this.annotations = annotations;
			this.#readStatus = read ? read.status : undefined;
			this.rating = read?.rating ?? 0;
			const newest = reads[0] ?? null;
			const saved = newest && this.#cfiIn(newest);
			this.#visit = this.at?.startsWith("epubcfi(") ? this.at : null;
			if (this.#visit && !(await this.#openAt(this.#visit))) this.#visit = null;
			if (!this.#visit) {
				if (saved && (await this.#openAt(saved))) await this.#startPage(saved);
				else await view.init({});
				if (!saved && newest && newest.fraction > 0 && newest.fraction < 1)
					await view.goToFraction(newest.fraction).catch(() => {});
			}
			this.#loadedPosition = this.#visit ? (view.lastLocation?.cfi ?? null) : saved;
			this.#followed = newest;
			this.#ready = true;
			this.status = "ready";
			this.#count("");
			if (this.#visit) this.#showResumed(null, newest);
			else if (newest?.device && !sync.isOwn(newest))
				this.#showResumed(newest.device, reads.find(sync.isOwn) ?? null);
			this.#schedulePoke();
		} catch (e) {
			if (this.#destroyed) return;
			console.error(e);
			await this.#fail(e);
		}
	}

	async #openAt(cfi: string) {
		if (!this.view?.resolveNavigation(cfi)) return false;
		try {
			await this.view.init({ lastLocation: cfi });
			return true;
		} catch (e) {
			console.warn("could not open position", e);
			return false;
		}
	}

	async #fetchFile() {
		const url = platform.kind === "mock" && this.src ? this.src : bookFileUrl(this.id, this.format);
		let res: Response;
		try {
			res = await platform.fetchFile(url);
		} catch (e) {
			throw new MissingFile(String(e));
		}
		if (!res.ok) throw new MissingFile(`${res.status} ${res.statusText}`);
		const blob = await res.blob();
		const ext = EXTENSIONS[this.format.toUpperCase()] ?? this.format.toLowerCase();
		return new File([blob], `book-${this.id}.${ext}`, { type: blob.type });
	}

	async #fail(e: unknown) {
		const { NotFoundError, UnsupportedTypeError } = await import("foliate-js/view.js");
		this.view?.remove();
		this.view = null;
		if (e instanceof MissingFile || e instanceof NotFoundError) {
			this.errorKind = "missing";
			this.errorMessage = "The book file could not be found. It may have been moved or deleted.";
		} else if (e instanceof UnsupportedTypeError) {
			this.errorKind = "unsupported";
			this.errorMessage = "This file type is not supported by the built-in reader.";
		} else {
			this.errorKind = "failed";
			this.errorMessage =
				"This book could not be opened. The file may be damaged, or protected by DRM.";
		}
		this.status = "error";
	}

	#guardResources(book: FoliateBook) {
		book.transformTarget?.addEventListener("data", (e) => {
			const detail = (e as CustomEvent<{ data: unknown }>).detail;
			detail.data = Promise.resolve(detail.data).catch((err: unknown) => {
				console.warn("failed to load resource", err);
				return "";
			});
		});
	}

	#listen(view: View) {
		const on = (name: string, fn: (detail: never) => void) =>
			view.addEventListener(name, (e) => fn((e as CustomEvent).detail as never));
		on("load", (d: { doc: Document; index: number }) => this.#onLoad(d));
		on("relocate", (d: RelocateDetail) => this.#onRelocate(d));
		on("create-overlay", (d: { index: number }) => this.#drawAnnotations(d.index));
		on(
			"draw-annotation",
			(d: { draw: (f: unknown, o: unknown) => void; annotation: { color?: string } }) =>
				d.draw(
					(rects: DOMRectList, options: { color?: string }) =>
						this.#Overlayer!.highlight(this.#start?.trim(rects) ?? rects, options),
					{ color: d.annotation.color === FOUND ? this.#ribbon() : colorValue(d.annotation.color) }
				)
		);
		on("show-annotation", (d: { value: string; range: Range }) => this.#onShowAnnotation(d));
		view.addEventListener("external-link", (e) => {
			e.preventDefault();
			void openLink((e as CustomEvent<{ href_: string }>).detail.href_);
		});
		view.addEventListener("scroll", () => this.#dismissFloating(), true);
		view.history.addEventListener("index-change", () => this.#onHistory());
	}

	#ribbon() {
		return getComputedStyle(document.documentElement).getPropertyValue("--ribbon");
	}

	#onHistory() {
		if (this.#ready && this.#visit) {
			this.#endVisit();
			this.#save();
		}
		const h = this.view?.history;
		clearTimeout(this.#jumpTimer);
		if (!this.#ready || this.#following || !h?.canGoBack) {
			this.jumpBack = false;
			return;
		}
		this.jumpBack = true;
		this.#jumpTimer = setTimeout(() => (this.jumpBack = false), NOTICE_MS);
	}

	returnToPrevious() {
		this.view?.history.back();
	}

	applyPrefs(p: Prefs, theme: ThemeName, palette: Palette) {
		this.#prefs = p;
		this.#theme = theme;
		this.#palette = palette;
		this.#apply();
	}

	#apply() {
		const view = this.view;
		const p = this.#prefs;
		if (!view || !p) return;
		const r = view.renderer;
		const c = this.#palette;
		view.style.setProperty("--overlayer-highlight-opacity", c.highlightOpacity);
		view.style.setProperty("--overlayer-highlight-blend-mode", c.highlightBlend);
		if (this.fixed) {
			view.style.padding = "52px 0 66px";
			r.setAttribute("zoom", p.zoom);
			return;
		}
		r.setStyles?.(buildCss(p, this.#theme, c));
		r.setAttribute("flow", p.flow);
		r.setAttribute("gap", `${p.margin}%`);
		r.setAttribute("max-inline-size", `${p.lineWidth}px`);
		r.setAttribute("max-column-count", String(p.columns));
		void this.#start?.refit();
	}

	#onLoad({ doc, index }: { doc: Document; index: number }) {
		for (const img of doc.querySelectorAll<HTMLImageElement>("img[srcset]")) {
			if (img.getAttribute("src")?.startsWith("blob:") && !img.srcset.includes("blob:"))
				img.removeAttribute("srcset");
		}
		doc.addEventListener("click", (e) => {
			if ((e.target as Element | null)?.closest?.("a, area, [*|href]")) e.preventDefault();
		});
		doc.addEventListener("keydown", (e) => this.onKey(e));
		doc.addEventListener("pointermove", (e) => this.onPointerMove(e));
		doc.addEventListener("click", (e) => this.#onClick(e, doc));
		doc.addEventListener("dblclick", () => clearTimeout(this.#clickTimer));
		doc.addEventListener("wheel", (e) => this.#onWheel(e), { passive: true });
		if (this.fixed) return;
		let pointerDown = false;
		let timer: ReturnType<typeof setTimeout> | undefined;
		const check = () => this.#checkSelection(doc, index);
		doc.addEventListener("pointerdown", () => {
			pointerDown = true;
			clearTimeout(timer);
			this.selection = null;
		});
		for (const end of ["pointerup", "pointercancel"] as const)
			doc.addEventListener(end, () => {
				pointerDown = false;
				clearTimeout(timer);
				timer = setTimeout(check, 30);
			});
		doc.addEventListener("selectionchange", () => {
			if (pointerDown) return;
			clearTimeout(timer);
			timer = setTimeout(check, 350);
		});
	}

	#frameBox(doc: Document, r: DOMRect | DOMRectReadOnly): Box {
		const f = doc.defaultView?.frameElement?.getBoundingClientRect();
		return {
			left: r.left + (f?.left ?? 0),
			top: r.top + (f?.top ?? 0),
			width: r.width,
			height: r.height
		};
	}

	#checkSelection(doc: Document, index: number) {
		const view = this.view;
		const sel = doc.getSelection();
		if (!view || !sel || sel.isCollapsed || !sel.rangeCount) {
			this.selection = null;
			return;
		}
		const range = sel.getRangeAt(0);
		const text = sel.toString().replace(/\s+/g, " ").trim();
		if (!text) {
			this.selection = null;
			return;
		}
		const rects = Array.from(range.getClientRects()).filter((r) => r.width > 1);
		const first = rects[0] ?? range.getBoundingClientRect();
		const bounds = this.#frameBox(doc, range.getBoundingClientRect());
		const box = this.#frameBox(doc, first);
		box.left = bounds.left;
		box.width = bounds.width;
		this.selection = {
			cfi: view.getCFI(index, range),
			text,
			index,
			chapter: view.getProgressOf(index, range)?.tocItem?.label ?? this.place?.chapter ?? "",
			box,
			bottom: bounds.top + bounds.height
		};
		this.editor = null;
	}

	#dismissFloating() {
		this.selection = null;
		this.editor = null;
	}

	clearSelection() {
		this.view?.deselect();
		this.selection = null;
	}

	#onClick(e: MouseEvent, doc: Document) {
		const host = this.#host;
		if (!host || !this.view) return;
		const target = e.target as Element | null;
		if (target?.closest?.("a[href]")) return;
		if (this.editor) {
			this.editor = null;
			return;
		}
		const sel = doc.getSelection();
		if (sel && !sel.isCollapsed) return;

		const frame = doc.defaultView?.frameElement?.getBoundingClientRect();
		const hostBox = host.getBoundingClientRect();
		const x = ((frame?.left ?? 0) + e.clientX - hostBox.left) / hostBox.width;
		const paged = this.fixed || this.#prefs?.flow !== "scrolled";
		const edge = paged && (x < 0.14 || x > 0.86);

		if (target instanceof (doc.defaultView as Window & typeof globalThis).HTMLImageElement) {
			if (!edge && !this.fixed && target.naturalWidth > 120) {
				this.lightbox = target.currentSrc || target.src;
				return;
			}
		}

		setTimeout(() => {
			if (this.#annotationClicked) {
				this.#annotationClicked = false;
				return;
			}
			if (this.panel) return;
			if (edge) {
				if (x < 0.5) void this.view?.goLeft();
				else void this.view?.goRight();
				return;
			}
			clearTimeout(this.#clickTimer);
			this.#clickTimer = setTimeout(() => {
				const s = doc.getSelection();
				if (s && !s.isCollapsed) return;
				this.chromeVisible = !this.chromeVisible;
				if (this.chromeVisible) this.#schedulePoke();
			}, 220);
		}, 0);
	}

	#onWheel(e: WheelEvent) {
		const view = this.view;
		if (!view || this.#wheelLock || this.panel) return;
		if (!this.fixed && this.#prefs?.flow === "scrolled") return;
		if (e.ctrlKey) return;
		if (this.fixed) {
			const r = view.renderer;
			if (r.scrollHeight > r.clientHeight + 2 || r.scrollWidth > r.clientWidth + 2) return;
		}
		const d = Math.abs(e.deltaY) > Math.abs(e.deltaX) ? e.deltaY : e.deltaX;
		if (Math.abs(d) < 24) return;
		this.#wheelLock = true;
		setTimeout(() => (this.#wheelLock = false), 380);
		if (d > 0) void view.next();
		else void view.prev();
	}

	onPointerMove(e: PointerEvent) {
		this.#wake();
		if (e.pointerType === "mouse") this.poke();
	}

	poke() {
		this.chromeVisible = true;
		this.#schedulePoke();
	}

	#schedulePoke() {
		clearTimeout(this.#chromeTimer);
		this.#chromeTimer = setTimeout(() => {
			if (this.chromeHeld || this.panel || this.appearanceOpen || this.selection || this.editor) {
				this.#schedulePoke();
				return;
			}
			this.chromeVisible = false;
		}, 3000);
	}

	onKey(e: KeyboardEvent) {
		this.#wake();
		const view = this.view;
		const t = e.target as HTMLElement | null;
		if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.isContentEditable)) return;
		if (t?.tagName === "BUTTON" && (e.key === " " || e.key === "Enter")) return;
		if (t?.closest?.("[data-slot=slider], [role=dialog], [role=listbox]")) return;
		if (e.ctrlKey || e.metaKey) {
			if (e.key === "f") {
				e.preventDefault();
				if (this.canSearch) this.openPanel("search");
			} else if (e.key === "d") {
				e.preventDefault();
				void this.toggleBookmark();
			}
			return;
		}
		if (e.altKey || !view) return;
		const key = e.key;
		if (key === "Escape") {
			if (this.lightbox) this.lightbox = null;
			else if (this.editor) this.editor = null;
			else if (this.selection) this.clearSelection();
			else if (this.panel) this.panel = null;
			else if (this.appearanceOpen) this.appearanceOpen = false;
			else if (this.fullscreen) void this.toggleFullscreen();
			return;
		}
		if (this.panel || this.appearanceOpen || this.lightbox) return;
		const scrolled = !this.fixed && this.#prefs?.flow === "scrolled";
		let handled = true;
		if (key === "ArrowLeft") void view.goLeft();
		else if (key === "ArrowRight") void view.goRight();
		else if (key === "PageDown" || (key === " " && !e.shiftKey)) void view.next();
		else if (key === "PageUp" || (key === " " && e.shiftKey)) void view.prev();
		else if (key === "ArrowDown") void (scrolled ? view.next(72) : view.next());
		else if (key === "ArrowUp") void (scrolled ? view.prev(72) : view.prev());
		else if (key === "Home") void view.goToFraction(0);
		else if (key === "End") void view.goToFraction(1);
		else if (key === "t") this.openPanel("toc");
		else if (key === "/" && this.canSearch) this.openPanel("search");
		else if (key === "f") void this.toggleFullscreen();
		else if (key === "b") void this.toggleBookmark();
		else handled = false;
		if (handled) {
			e.preventDefault();
			this.poke();
		}
	}

	openPanel(tab: PanelTab) {
		this.panel = tab;
		this.appearanceOpen = false;
	}

	async toggleFullscreen() {
		try {
			this.fullscreen = await platform.toggleFullscreen();
		} catch (e) {
			console.error(e);
		}
	}

	#onRelocate(d: RelocateDetail) {
		const view = this.view;
		if (!view) return;
		if (d.reason !== "selection") this.#dismissFloating();
		let fraction = d.fraction ?? 0;
		let page: Place["page"] = null;
		if (this.fixed && d.section) {
			page = { current: d.section.current + 1, total: d.section.total };
			fraction = page.current / page.total;
		}
		if (fraction >= THE_END || this.#atBottom()) fraction = 1;
		this.place = {
			fraction: Math.min(1, Math.max(0, fraction)),
			chapter: d.tocItem?.label?.trim() ?? "",
			tocHref: d.tocItem?.href ?? null,
			minutesLeft: this.fixed ? null : (d.time?.total ?? null),
			chapterMinutesLeft: this.fixed ? null : (d.time?.section ?? null),
			page
		};
		this.#updateFeet();
		if (!this.#ready) return;
		const reason = this.#reason;
		if (this.#visit && reason !== "anchor" && !this.#visits(d.cfi)) this.#endVisit();
		this.#count(reason);
		if (this.#visit || reason === "anchor" || this.#following || d.cfi === this.#loadedPosition) return;
		this.finished = this.place.fraction === 1 && this.#readStatus !== "read" && !this.#dismissed;
		this.#wake();
		if (this.#checking) this.#unsaved = true;
		else this.#save();
	}

	#visits(position: string) {
		const cfi = this.#cfi;
		if (!cfi || !this.#visit) return false;
		return cfi.compare(cfi.collapse(position), cfi.collapse(this.#visit)) <= 0;
	}

	#endVisit() {
		const value = this.#visit;
		this.#visit = null;
		if (!value || this.fixed) return;
		const under = this.annotations.find((a) => a.kind === "highlight" && a.position === value);
		if (under) this.#draw(under);
		else void this.view?.deleteAnnotation({ value }).catch(() => {});
	}

	#save() {
		const here = this.#here();
		this.#unsaved = false;
		if (!here) return;
		this.#loadedPosition = here.cfi;
		sync.addPosition({ book: this.id, at: Date.now(), ...here });
	}

	#wake() {
		const idle = Date.now() - this.#activeAt;
		this.#activeAt = Date.now();
		if (idle > IDLE_MS) void this.resume();
	}

	#extent(): [number, number] {
		const { place, view } = this;
		const section = view?.lastLocation?.section;
		if (!place || !view || !section) return [0, 0];
		if (place.page) return [(place.page.current - 1) / place.page.total, place.fraction];
		const { scrolled, size = 0, viewSize = 0, pages = 0 } = view.renderer;
		const [start = 0, end = 0] = this.sectionFractions.slice(section.current);
		const share = Math.max(0, end - start);
		if (scrolled) return [place.fraction, place.fraction + (viewSize ? (share * size) / viewSize : 0)];
		return [place.fraction - (pages > 2 ? share / (pages - 2) : 0), place.fraction];
	}

	#count(reason: string) {
		if (document.visibilityState === "hidden" || this.#visit) return;
		const [from, to] = this.#extent().map((f) => Math.min(1, Math.max(0, f)));
		if (reason === "anchor") this.#clock.adjust(from, to);
		else if (this.view?.renderer.scrolled) this.#clock.scroll(from, to);
		else this.#clock.turn(from, to);
	}

	#onRead(span: sync.Span) {
		sync.addSpan(this.id, span, this.place?.page?.total ?? null);
		if (this.#readStatus !== null && this.#readStatus !== "want") return;
		this.#readStatus = "reading";
		sync.addStatus(this.id, "reading");
	}

	#settle() {
		this.#clock.stop();
		if (this.#unsaved) this.#save();
	}

	pause() {
		this.#settle();
		void sync.send(true);
	}

	async resume() {
		if (!this.#ready || this.#checking) return;
		this.#count("");
		this.#checking = true;
		try {
			await this.#check();
		} catch (e) {
			console.warn("could not look for newer reading", e);
		}
		this.#checking = false;
		if (this.#unsaved) this.#save();
	}

	async #check() {
		const before = this.annotations;
		const [reads, annotations] = await Promise.race([
			Promise.all([sync.positions(this.id), sync.annotations(this.id)]),
			new Promise<never>((_, reject) => setTimeout(reject, CHECK_MS, "timed out"))
		]);
		if (this.#destroyed) return;
		if (this.annotations === before) this.#adopt(annotations);
		const newest = reads[0];
		if (!newest || this.#knows(newest) || this.editor || this.selection) return;
		if (this.#visit) {
			this.#followed = newest;
			return this.#showResumed(null, newest);
		}
		const back = this.#here();
		this.#unsaved = false;
		await this.#follow(newest);
		this.#followed = newest;
		const from = sync.isOwn(newest) ? "another tab" : (newest.device ?? "another device");
		this.#showResumed(from, back);
	}

	#knows(read: ReadAt) {
		if (sync.isOwn(read) && read.cfi === this.#loadedPosition) return true;
		const last = this.#followed;
		return (
			last?.source === read.source &&
			last.cfi === read.cfi &&
			last.fraction === read.fraction &&
			Math.abs(last.at - read.at) < SAME_TIME_MS
		);
	}

	#adopt(annotations: Annotation[]) {
		const old = new Map(this.annotations.map((a) => [a.id, a]));
		this.annotations = annotations;
		for (const a of annotations) {
			const before = old.get(a.id);
			old.delete(a.id);
			if (a.kind === "highlight" && (before?.color !== a.color || before?.position !== a.position))
				this.#draw(a);
		}
		for (const a of old.values())
			if (a.kind === "highlight") void this.view?.deleteAnnotation({ value: a.position });
	}

	#cfiIn(spot: Spot) {
		const same = spot.format?.toUpperCase() === this.format.toUpperCase();
		return same && spot.cfi && this.view?.resolveNavigation(spot.cfi) ? spot.cfi : null;
	}

	#here() {
		const loc = this.view?.lastLocation;
		return loc ? { format: this.format, cfi: loc.cfi, fraction: this.place?.fraction ?? 0 } : null;
	}

	async #goTo(spot: Spot) {
		const cfi = this.#cfiIn(spot);
		if (cfi) {
			await this.view?.goTo(cfi);
			await this.#startPage(cfi);
		} else await this.view?.goToFraction(spot.fraction);
	}

	async #startPage(cfi: string) {
		await this.#start
			?.show(cfi)
			.catch((e: unknown) => console.warn("could not start the page at the position", e));
	}

	async #follow(spot: Spot) {
		this.#following = true;
		try {
			await this.#goTo(spot);
			this.#loadedPosition = spot.cfi;
		} catch (e) {
			console.warn("could not follow", e);
		} finally {
			this.#following = false;
		}
	}

	#showResumed(from: string | null, back: Spot | null) {
		const far = back && Math.round(back.fraction * 100) !== Math.round((this.place?.fraction ?? 0) * 100);
		this.resumed = from || far ? { from, back: far ? back : null, fresh: true } : null;
		clearTimeout(this.#resumedTimer);
		this.#resumedTimer = setTimeout(() => {
			if (from) this.resumed = null;
			else if (this.resumed) this.resumed.fresh = false;
		}, NOTICE_MS);
	}

	async goBack() {
		const back = this.resumed?.back;
		this.resumed = null;
		if (back) await this.#goTo(back).catch(() => {});
	}

	markRead() {
		this.#readStatus = "read";
		this.finished = false;
		sync.addStatus(this.id, "read", this.rating || null);
	}

	dismissFinished() {
		this.#dismissed = true;
		this.finished = false;
	}

	#atBottom() {
		const r = this.view?.renderer;
		return !!r?.scrolled && !!r.atEnd && (r.viewSize ?? 0) - (r.end ?? 0) <= 2;
	}

	#updateFeet() {
		const feet = this.view?.renderer.feet;
		const place = this.place;
		if (!feet?.length || !place) return;
		const percent = `${Math.round(place.fraction * 100)}%`;
		for (const f of feet) f.textContent = "";
		if (feet.length === 1) feet[0].textContent = [place.chapter, percent].filter(Boolean).join("  ·  ");
		else {
			feet[0].textContent = place.chapter;
			feet[feet.length - 1].textContent = percent;
		}
	}

	async flush() {
		this.#settle();
		await sync.send();
	}

	#isHere(position: string): boolean {
		const loc = this.view?.lastLocation;
		const cfi = this.#cfi;
		if (!loc || !cfi) return false;
		if (this.fixed) return position === loc.cfi;
		try {
			const start = cfi.collapse(position);
			return (
				cfi.compare(start, cfi.collapse(loc.cfi)) >= 0 &&
				cfi.compare(start, cfi.collapse(loc.cfi, true)) < 0
			);
		} catch {
			return false;
		}
	}

	#indexOf(a: Annotation): number {
		let i = this.#indexCache.get(a.id);
		if (i === undefined) {
			try {
				const r = this.view?.resolveNavigation(a.position);
				i = r && !(r instanceof Promise) ? r.index : -1;
			} catch {
				i = -1;
			}
			this.#indexCache.set(a.id, i);
		}
		return i;
	}

	#drawAnnotations(index: number) {
		for (const a of this.annotations)
			if (a.kind === "highlight" && this.#indexOf(a) === index) this.#draw(a);
		const value = this.#visit;
		if (value && !this.fixed && this.view?.resolveNavigation(value)?.index === index)
			this.view.addAnnotation({ value, color: FOUND }).catch(() => {});
	}

	#draw(a: Annotation) {
		if (this.fixed) return;
		this.view?.addAnnotation({ value: a.position, color: a.color ?? "yellow" }).catch(() => {});
	}

	#onShowAnnotation({ value, range }: { value: string; range: Range }) {
		const a = this.annotations.find((x) => x.position === value);
		if (!a) return;
		this.#annotationClicked = true;
		const doc = range.startContainer.ownerDocument;
		if (!doc) return;
		const rects = Array.from(range.getClientRects()).filter((r) => r.width > 1);
		const first = rects[0] ?? range.getBoundingClientRect();
		const box = this.#frameBox(doc, first);
		const bounds = this.#frameBox(doc, range.getBoundingClientRect());
		box.left = bounds.left;
		box.width = bounds.width;
		this.selection = null;
		this.editor = { id: a.id, box };
	}

	#rangeOf(position: string, doc: Document) {
		try {
			const at = this.view?.resolveNavigation(position)?.anchor?.(doc);
			return at && "startContainer" in at ? at : null;
		} catch {
			return null;
		}
	}

	#join(sel: Selection) {
		const view = this.view;
		const doc = view?.renderer.getContents().find((c) => c.index === sel.index)?.doc;
		const range = doc && this.#rangeOf(sel.cfi, doc);
		const selected = doc?.getSelection();
		if (!view || !range || !selected) return { ...sel, old: [], covered: false };
		const whole = range.cloneRange();
		let covered = false;
		const old = this.sortedAnnotations.filter((a) => {
			if (a.kind !== "highlight" || this.#indexOf(a) !== sel.index) return false;
			const at = this.#rangeOf(a.position, doc);
			if (!at || range.compareBoundaryPoints(Range.START_TO_END, at) <= 0) return false;
			if (range.compareBoundaryPoints(Range.END_TO_START, at) >= 0) return false;
			const starts = range.compareBoundaryPoints(Range.START_TO_START, at) >= 0;
			const ends = range.compareBoundaryPoints(Range.END_TO_END, at) <= 0;
			covered = starts && ends;
			if (whole.compareBoundaryPoints(Range.START_TO_START, at) > 0)
				whole.setStart(at.startContainer, at.startOffset);
			if (whole.compareBoundaryPoints(Range.END_TO_END, at) < 0)
				whole.setEnd(at.endContainer, at.endOffset);
			return true;
		});
		if (!old.length) return { ...sel, old, covered };
		selected.removeAllRanges();
		selected.addRange(whole);
		return {
			cfi: view.getCFI(sel.index, whole),
			text: selected.toString().replace(/\s+/g, " ").trim(),
			chapter: view.getProgressOf(sel.index, whole)?.tocItem?.label ?? sel.chapter,
			old,
			covered: covered && old.length === 1
		};
	}

	async createHighlight(color: string | null, withNote = false) {
		const sel = this.selection;
		if (!sel) return;
		const { cfi, text, chapter, old, covered } = this.#join(sel);
		this.clearSelection();
		const ink = color ?? old[0]?.color ?? "yellow";
		let id = old[0]?.id;
		if (!covered) {
			id = sync.newId();
			const now = new Date().toISOString();
			const a: Annotation = {
				id,
				bookId: this.id,
				kind: "highlight",
				position: cfi,
				text,
				note: old.flatMap((o) => o.note ?? []).join("\n\n") || null,
				color: ink,
				chapter: chapter || null,
				created: now,
				updated: now
			};
			for (const o of old) void this.removeAnnotation(o.id);
			this.annotations = [...this.annotations, a];
			this.#indexCache.set(id, sel.index);
			this.#draw(a);
			sync.addAnnotation(a);
		} else if (old[0].color !== ink) void this.updateAnnotation(id, { color: ink });
		if (withNote) this.editor = { id, box: sel.box };
	}

	async updateAnnotation(id: string, patch: Partial<Pick<Annotation, "note" | "color">>) {
		const a = this.annotations.find((x) => x.id === id);
		if (!a) return;
		const next: Annotation = { ...a, ...patch, updated: new Date().toISOString() };
		this.annotations = this.annotations.map((x) => (x.id === id ? next : x));
		if (patch.color && next.kind === "highlight") this.#draw(next);
		sync.addAnnotation(next);
	}

	async removeAnnotation(id: string) {
		const a = this.annotations.find((x) => x.id === id);
		if (!a) return;
		this.annotations = this.annotations.filter((x) => x.id !== id);
		if (this.editor?.id === id) this.editor = null;
		if (a.kind === "highlight") void this.view?.deleteAnnotation({ value: a.position });
		sync.addAnnotation(a, true);
	}

	async toggleBookmark() {
		const view = this.view;
		const loc = view?.lastLocation;
		if (!view || !loc) return;
		const existing = this.annotations.filter(
			(a) => a.kind === "bookmark" && this.#isHere(a.position)
		);
		if (existing.length) {
			for (const a of existing) await this.removeAnnotation(a.id);
			return;
		}
		const now = new Date().toISOString();
		const text = loc.range?.toString().replace(/\s+/g, " ").trim().slice(0, 160) ?? "";
		const a: Annotation = {
			id: sync.newId(),
			bookId: this.id,
			kind: "bookmark",
			position: loc.cfi,
			text: text || null,
			note: null,
			color: null,
			chapter: loc.tocItem?.label?.trim() || null,
			created: now,
			updated: now
		};
		this.annotations = [...this.annotations, a];
		sync.addAnnotation(a);
	}

	get sortedAnnotations() {
		const cfi = this.#cfi;
		const list = [...this.annotations];
		if (!cfi) return list;
		return list.sort((a, b) => {
			try {
				return cfi.compare(a.position, b.position);
			} catch {
				return 0;
			}
		});
	}

	async goToAnnotation(a: Annotation) {
		this.panel = null;
		await this.view?.goTo(a.position)?.catch(() => {});
	}

	goToToc(href: string) {
		this.panel = null;
		void this.view?.goTo(href);
	}

	goToFraction(f: number) {
		void this.view?.goToFraction(f);
	}

	goToPage(page: number) {
		void this.view?.goTo(page - 1);
	}

	queueSearch(query: string) {
		this.search.query = query;
		clearTimeout(this.#searchTimer);
		if (query.trim().length < 2) {
			if (!query.trim()) this.clearSearch(true);
			return;
		}
		this.#searchTimer = setTimeout(() => void this.runSearch(), 450);
	}

	async runSearch() {
		const view = this.view;
		const query = this.search.query.trim();
		clearTimeout(this.#searchTimer);
		if (!view || !query) return;
		const run = ++this.#searchRun;
		view.clearSearch();
		Object.assign(this.search, {
			running: true,
			progress: 0,
			done: false,
			total: 0,
			active: -1,
			groups: []
		});
		const groups: SearchGroup[] = [];
		let total = 0;
		try {
			for await (const r of view.search({
				query,
				draw: this.#Overlayer!.highlight as never,
				drawOptions: { color: this.#ribbon() }
			})) {
				if (run !== this.#searchRun) return;
				if (r === "done") break;
				if ("progress" in r) this.search.progress = r.progress;
				else {
					groups.push({ label: r.label, hits: r.subitems });
					total += r.subitems.length;
					this.search.groups = [...groups];
					this.search.total = total;
					if (total >= MAX_SEARCH_HITS) break;
				}
			}
		} catch (e) {
			console.error(e);
		}
		if (run === this.#searchRun) Object.assign(this.search, { running: false, done: true });
	}

	async goToHit(i: number) {
		const hits = this.searchHits;
		if (i < 0 || i >= hits.length) return;
		this.search.active = i;
		await this.view?.goTo(hits[i].cfi);
	}

	clearSearch(keepQuery = false) {
		this.#searchRun++;
		clearTimeout(this.#searchTimer);
		this.view?.clearSearch();
		Object.assign(this.search, {
			query: keepQuery ? this.search.query : "",
			running: false,
			progress: 0,
			done: false,
			total: 0,
			active: -1,
			groups: []
		});
	}

	async openExternally() {
		if (platform.caps.openExternally) await api.openExternally(this.id, this.format);
		else saveFile(bookFileUrl(this.id, this.format, true));
	}

	destroy() {
		this.#destroyed = true;
		this.pause();
		clearTimeout(this.#resumedTimer);
		clearTimeout(this.#chromeTimer);
		clearTimeout(this.#clickTimer);
		clearTimeout(this.#jumpTimer);
		clearTimeout(this.#searchTimer);
		const view = this.view;
		this.view = null;
		if (view) {
			try {
				view.book?.destroy?.();
				view.close();
			} catch (e) {
				console.warn(e);
			}
			view.remove();
		}
	}
}

class MissingFile extends Error {}

function orElse<T>(value: T) {
	return (e: unknown) => {
		console.error(e);
		return value;
	};
}
