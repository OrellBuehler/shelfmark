import { untrack } from "svelte";
import { toast } from "svelte-sonner";
import {
	api,
	reviewImageUrl,
	type BlockShape,
	type ConversionReview,
	type Inline,
	type PageRect,
	type ReviewBlock,
	type ReviewSpot
} from "#lib/api";
import { errorMessage } from "#lib/format";
import { lib } from "#lib/stores/library.svelte";
import { isBlank, joined, lengthOf, pagesIn, plain } from "./text";

export interface Item {
	key: number;
	from: number | null;
	block: ReviewBlock;
}

interface Snapshot {
	items: Item[];
	spots: ReviewSpot[];
	page: number;
}

export const KINDS = {
	paragraph: "Paragraph",
	"heading-1": "Chapter title",
	"heading-2": "Heading 2",
	"heading-3": "Heading 3",
	"heading-4": "Heading 4",
	bullet: "List item",
	numbered: "Numbered item",
	code: "Code"
} as const;

export type Kind = keyof typeof KINDS;

const NOWHERE: PageRect = [0, 0, 0, 0];
const HISTORY = 200;
const PAUSE = 1500;

export function kindOf(shape: BlockShape): Kind | "table" | "pictures" | "page" {
	if (typeof shape === "string") return shape;
	if ("heading" in shape) return `heading-${Math.min(shape.heading, 4)}` as Kind;
	if ("numbered" in shape) return "numbered";
	if ("table" in shape) return "table";
	return "pictures" in shape ? "pictures" : "page";
}

export function isWritten(block: ReviewBlock) {
	return kindOf(block.shape) in KINDS;
}

export function rectOn(block: ReviewBlock, page: number) {
	return block.origins.find((o) => o.page === page)?.rect ?? null;
}

const around = (a: PageRect, b: PageRect | null): PageRect =>
	b ? [Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.max(a[2], b[2]), Math.max(a[3], b[3])] : a;
const area = ([x0, y0, x1, y1]: PageRect) => (x1 - x0) * (y1 - y0);
const holds = ([x0, y0, x1, y1]: PageRect, x: number, y: number) => x >= x0 && x <= x1 && y >= y0 && y <= y1;
const beside = (a: PageRect, b: PageRect) => a[0] < b[2] && b[0] < a[2];

export class Review {
	status = $state<"loading" | "ready" | "error">("loading");
	error = $state("");
	title = $state("");
	saving = $state(false);
	page = $state(0);
	spot = $state<number | null>(null);
	selected = $state<number | null>(null);
	caret = $state.raw<{ key: number; offset: number } | null>(null);
	data = $state.raw<ConversionReview | null>(null);
	items = $state.raw<Item[]>([]);
	spots = $state.raw<ReviewSpot[]>([]);
	private past = $state.raw<Snapshot[]>([]);
	private saved = $state.raw<{ items: Item[]; spots: ReviewSpot[] }>({ items: [], spots: [] });
	private typing = { key: -1, at: 0 };
	private next = 0;
	private opened = "";

	dirty = $derived(this.items !== this.saved.items || this.spots !== this.saved.spots);
	canUndo = $derived(this.past.length > 0);
	open = $derived(this.spots.filter((s) => !s.done).length);
	visible = $derived(this.items.filter((item) => item.block.origins.some((o) => o.page === this.page)));
	current = $derived(this.visible.find((item) => item.key === this.selected) ?? null);
	active = $derived(this.spot === null || this.spots[this.spot]?.page !== this.page ? null : this.spots[this.spot]);
	spotKey = $derived.by(() => {
		if (!this.active?.text) return null;
		const [x0, y0, x1, y1] = this.active.rect;
		return this.at((x0 + x1) / 2, (y0 + y1) / 2)?.key ?? null;
	});

	constructor(readonly id: number) {}

	async load() {
		try {
			const [book, data] = await Promise.all([api.getBook(this.id), api.review(this.id)]);
			this.title = book.title;
			this.opened = data.version;
			this.show(data);
			this.status = "ready";
			const first = this.spots.findIndex((s) => !s.done);
			if (first >= 0) this.goTo(first);
			else this.turn(this.items.find((item) => item.block.origins.length)?.block.origins[0].page ?? 0);
		} catch (e) {
			this.error = errorMessage(e);
			this.status = "error";
		}
	}

	private show(data: ConversionReview) {
		this.data = data;
		this.items = data.blocks.map((block, from) => ({ key: this.next++, from, block }));
		this.spots = data.spots;
		this.saved = { items: this.items, spots: this.spots };
		this.past = [];
		this.typing.key = -1;
		this.selected = null;
		this.caret = null;
	}

	pageUrl(page: number) {
		return reviewImageUrl(this.id, "page", page, this.opened);
	}

	pictureUrl(picture: number) {
		return reviewImageUrl(this.id, "picture", picture, this.data!.version);
	}

	private remember() {
		this.past = [...this.past.slice(-HISTORY), { items: this.items, spots: this.spots, page: this.page }];
		this.typing.key = -1;
	}

	undo() {
		const last = this.past.at(-1);
		if (!last) return;
		this.past = this.past.slice(0, -1);
		this.typing.key = -1;
		this.caret = null;
		this.items = last.items;
		this.spots = last.spots;
		this.page = last.page;
	}

	discard() {
		this.items = this.saved.items;
		this.spots = this.saved.spots;
	}

	private place(key: number) {
		return this.items.findIndex((item) => item.key === key);
	}

	private splice(at: number, remove: number, ...blocks: { key?: number; block: ReviewBlock }[]) {
		const added = blocks.map(({ key, block }) => ({ key: key ?? this.next++, from: null, block }));
		this.items = this.items.toSpliced(at, remove, ...added);
		return added.map((item) => item.key);
	}

	edit(key: number, change: (block: ReviewBlock) => ReviewBlock, typing = false) {
		const at = this.place(key);
		if (at < 0) return;
		const now = Date.now();
		if (!typing || this.typing.key !== key || now - this.typing.at > PAUSE) this.remember();
		if (typing) this.typing = { key, at: now };
		this.splice(at, 1, { key, block: change(this.items[at].block) });
	}

	write(key: number, text: Inline[]) {
		this.edit(key, (block) => ({ ...block, text }), true);
	}

	setKind(key: number, kind: Kind) {
		this.edit(key, (block) => {
			const heading = kind.startsWith("heading-");
			return { ...block, shape: this.shape(key, kind), text: heading ? plain(block.text) : block.text };
		});
	}

	setNumber(key: number, numbered: number) {
		if (Number.isInteger(numbered) && numbered >= 0) this.edit(key, (block) => ({ ...block, shape: { numbered } }));
	}

	private shape(key: number, kind: Kind): BlockShape {
		if (kind === "paragraph" || kind === "bullet" || kind === "code") return kind;
		if (kind !== "numbered") return { heading: Number(kind.at(-1)) };
		const before = this.items[this.place(key) - 1]?.block.shape;
		return { numbered: typeof before === "object" && "numbered" in before ? before.numbered + 1 : 1 };
	}

	move(key: number, by: -1 | 1) {
		const other = this.visible[this.visible.findIndex((item) => item.key === key) + by];
		if (!other) return;
		this.remember();
		const item = this.items[this.place(key)];
		const rest = this.items.filter((i) => i !== item);
		const at = rest.indexOf(other) + (by > 0 ? 1 : 0);
		this.items = rest.toSpliced(at, 0, item);
	}

	remove(key: number) {
		const at = this.place(key);
		if (at < 0) return;
		this.remember();
		const shown = this.visible.findIndex((item) => item.key === key);
		const near = this.visible[shown + 1] ?? this.visible[shown - 1];
		const block = this.items[at].block;
		this.splice(at, 1, ...pagesIn(block.text).map((shape) => ({ block: { ...block, shape, text: [], origins: [] } })));
		this.selected = near?.key ?? null;
	}

	addAfter(key: number | null) {
		const at = key === null ? this.opening() : this.place(key) + 1;
		this.insert(at, NOWHERE, key === null ? false : this.items[at - 1].block.boxed);
	}

	private insert(at: number, rect: PageRect, boxed: boolean) {
		this.remember();
		const origins = [{ page: this.page, rect }];
		const [key] = this.splice(at, 0, { block: { shape: "paragraph", text: [], large: false, boxed, id: null, origins } });
		this.focus(key, 0);
	}

	private opening() {
		const before = this.items.findLastIndex((item) => item.block.origins.some((o) => o.page < this.page));
		const last = Math.max(-1, ...(this.items[before]?.block.origins ?? []).map((o) => o.page));
		let at = before + 1;
		while (at - before - 1 < this.page - last && this.items[at] && kindOf(this.items[at].block.shape) === "page") at++;
		return at;
	}

	split(key: number, before: Inline[], after: Inline[]) {
		const at = this.place(key);
		if (at < 0) return;
		const { block } = this.items[at];
		const kind = kindOf(block.shape);
		if (isBlank(block.text) && (kind === "bullet" || kind === "numbered")) return this.setKind(key, "paragraph");
		this.remember();
		const { shape } = block;
		const next = typeof shape === "string" ? shape : "numbered" in shape ? { numbered: shape.numbered + 1 } : "paragraph";
		const start = after[0];
		if (typeof start === "object" && "text" in start) after = [{ text: [start.text[0].trimStart(), start.text[1]] }, ...after.slice(1)];
		const added = { ...block, shape: next, text: joined(after), id: null };
		const [, fresh] = this.splice(at, 1, { key, block: { ...block, text: before } }, { block: added });
		this.focus(fresh, 0);
	}

	merge(key: number) {
		const shown = this.visible.findIndex((item) => item.key === key);
		const above = this.visible[shown - 1];
		const item = this.visible[shown];
		if (!above || !item || !isWritten(item.block)) return;
		if (!isWritten(above.block)) return isBlank(item.block.text) ? this.remove(key) : undefined;
		this.remember();
		const start = lengthOf(above.block.text);
		const spaced = isBlank(above.block.text) || isBlank(item.block.text);
		const gap: Inline = above.block.shape === "code" ? "break" : { text: [" ", {}] };
		const text = joined([...above.block.text, ...(spaced ? [] : [gap]), ...item.block.text]);
		const heading = kindOf(above.block.shape).startsWith("heading-");
		const elsewhere = item.block.origins.filter((o) => !rectOn(above.block, o.page));
		const origins = above.block.origins.map(({ page, rect }) => ({ page, rect: around(rect, rectOn(item.block, page)) }));
		const block = { ...above.block, text: heading ? plain(text) : text, origins: [...origins, ...elsewhere] };
		this.splice(this.place(key), 1);
		this.splice(this.place(above.key), 1, { key: above.key, block });
		this.focus(above.key, start + (spaced || gap === "break" ? 0 : 1));
	}

	private focus(key: number, offset: number) {
		this.selected = key;
		this.caret = { key, offset };
	}

	at(x: number, y: number) {
		const found = this.visible
			.map((item) => ({ item, rect: rectOn(item.block, this.page)! }))
			.filter(({ rect }) => holds(rect, x, y))
			.sort((a, b) => area(a.rect) - area(b.rect));
		return found[0]?.item ?? null;
	}

	turn(page: number) {
		if (!this.data) return;
		this.page = Math.min(Math.max(page, 0), this.data.pages - 1);
		this.selected = null;
		this.caret = null;
		this.typing.key = -1;
	}

	goTo(spot: number) {
		this.turn(this.spots[spot].page);
		this.spot = spot;
		this.selected = untrack(() => this.spotKey);
	}

	step(by: -1 | 1) {
		const after = this.spots.findIndex((s) => s.page > this.page);
		const here = this.active ? this.spot! : by > 0 ? this.spots.findLastIndex((s) => s.page < this.page) : after < 0 ? this.spots.length : after;
		for (let at = here + by; at >= 0 && at < this.spots.length; at += by) if (!this.spots[at].done) return this.goTo(at);
		const rest = by > 0 ? this.spots.findIndex((s) => !s.done) : this.spots.findLastIndex((s) => !s.done);
		if (rest >= 0) this.goTo(rest);
	}

	private check(spot: number) {
		this.spots = this.spots.with(spot, { ...this.spots[spot], done: true });
	}

	confirm() {
		if (this.spot !== null && this.active && !this.active.done) {
			this.remember();
			this.check(this.spot);
		}
		this.step(1);
	}

	addText() {
		if (this.spot === null || !this.active) return;
		const { rect } = this.active;
		const placed = this.visible.map((item) => ({ item, rect: rectOn(item.block, this.page)! }));
		const above = placed.findLast((other) => other.rect[1] <= rect[1] && beside(other.rect, rect));
		const below = placed.find((other) => other.rect[1] > rect[1]);
		const last = placed.at(-1);
		const at = above
			? this.place(above.item.key) + 1
			: below
				? this.place(below.item.key)
				: last
					? this.place(last.item.key) + 1
					: this.opening();
		this.insert(at, rect, false);
		this.check(this.spot);
	}

	async save() {
		if (!this.data || !this.dirty || this.saving) return !this.dirty;
		this.saving = true;
		try {
			const blocks = this.items.map((item) => item.from ?? item.block);
			const done = this.spots.flatMap((s, at) => (s.done ? [at] : []));
			await api.saveReview(this.id, { version: this.data.version, blocks, done });
			this.show(await api.review(this.id));
			if (lib.ready) void lib.reload();
			toast.success("The EPUB is updated");
			return true;
		} catch (e) {
			toast.error("Could not save the EPUB", { description: errorMessage(e), duration: 10000 });
			return false;
		} finally {
			this.saving = false;
		}
	}
}
