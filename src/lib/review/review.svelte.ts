import { untrack } from "svelte";
import { toast } from "svelte-sonner";
import {
	api,
	reviewImageUrl,
	type BlockShape,
	type ConversionReview,
	type Inline,
	type PageRect,
	type ReviewAnswer,
	type ReviewBlock,
	type ReviewSpot,
	type VisionStatus
} from "#lib/api";
import { errorMessage, plural } from "#lib/format";
import { lib } from "#lib/stores/library.svelte";
import { isBlank, joined, lengthOf, pagesIn, plain, raw, replaced, written } from "./text";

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
const AT_ONCE = { claude: 3, server: 1 };
const MOST_ERRORS = 3;
const PAGE_PRICE = 0.05;

export interface Reader {
	id: keyof VisionStatus;
	name: string;
	host: string;
	billed: boolean;
}

export function readersOf({ claude, server }: VisionStatus): Reader[] {
	return [
		...(server ? [{ id: "server" as const, name: server.model.split("/").at(-1)!, host: new URL(server.url).host, billed: server.hasKey }] : []),
		...(claude ? [{ id: "claude" as const, name: "Claude", host: "Anthropic", billed: true }] : [])
	];
}

export const dollars = (cost: number) => `$${Math.max(cost, 0.01).toFixed(2)}`;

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
	readers = $state.raw<Reader[]>([]);
	asking = $state.raw<{ name: string; done: number; total: number } | null>(null);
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
	private stopped = false;
	private running = new Set<{ cancel(): void }>();
	private next = 0;
	private opened = "";

	dirty = $derived(this.items !== this.saved.items || this.spots !== this.saved.spots);
	canUndo = $derived(this.past.length > 0);
	open = $derived(this.spots.filter((s) => !s.done).length);
	unsure = $derived([...new Set(this.spots.filter((s) => !s.done).map((s) => s.page))]);
	price = $derived(dollars(this.unsure.length * PAGE_PRICE));
	visible = $derived(this.on(this.page));
	current = $derived(this.visible.find((item) => item.key === this.selected) ?? null);
	active = $derived(this.spot === null || this.spots[this.spot]?.page !== this.page ? null : this.spots[this.spot]);
	spotKey = $derived.by(() => {
		if (!this.active?.text) return null;
		const [x0, y0, x1, y1] = this.active.rect;
		return this.at((x0 + x1) / 2, (y0 + y1) / 2)?.key ?? null;
	});

	constructor(readonly id: number) {}

	private on(page: number) {
		return this.items.filter((item) => item.block.origins.some((o) => o.page === page));
	}

	async load() {
		try {
			const [book, data] = await Promise.all([api.getBook(this.id), api.review(this.id)]);
			this.title = book.title;
			this.opened = data.version;
			this.show(data);
			this.status = "ready";
			api.visionStatus().then((status) => (this.readers = readersOf(status)), () => {});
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
			return { ...block, shape: this.shape(this.place(key), kind), text: heading ? plain(block.text) : block.text };
		});
	}

	setNumber(key: number, numbered: number) {
		if (Number.isInteger(numbered) && numbered >= 0) this.edit(key, (block) => ({ ...block, shape: { numbered } }));
	}

	private shape(at: number, kind: Kind): BlockShape {
		if (kind === "paragraph" || kind === "bullet" || kind === "code") return kind;
		if (kind !== "numbered") return { heading: Number(kind.at(-1)) };
		const before = this.items[at - 1]?.block.shape;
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
		this.drop(at);
		this.selected = near?.key ?? null;
	}

	private drop(at: number) {
		const { block } = this.items[at];
		this.splice(at, 1, ...pagesIn(block.text).map((shape) => ({ block: { ...block, shape, text: [], origins: [] } })));
	}

	addAfter(key: number | null) {
		const at = key === null ? this.opening(this.page) : this.place(key) + 1;
		this.insert(at, NOWHERE, key === null ? false : this.items[at - 1].block.boxed);
	}

	private insert(at: number, rect: PageRect, boxed: boolean) {
		this.remember();
		const origins = [{ page: this.page, rect }];
		const [key] = this.splice(at, 0, { block: { shape: "paragraph", text: [], large: false, boxed, id: null, origins } });
		this.focus(key, 0);
	}

	private opening(page: number) {
		const before = this.items.findLastIndex((item) => item.block.origins.some((o) => o.page < page));
		const last = Math.max(-1, ...(this.items[before]?.block.origins ?? []).map((o) => o.page));
		let at = before + 1;
		while (at - before - 1 < page - last && this.items[at] && kindOf(this.items[at].block.shape) === "page") at++;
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
					: this.opening(this.page);
		this.insert(at, rect, false);
		this.check(this.spot);
	}

	async ask({ id, name }: Reader) {
		if (this.asking || this.saving) return;
		const pages = [...this.unsure];
		this.stopped = false;
		this.asking = { name, done: 0, total: pages.length };
		const errors: string[] = [];
		let read = 0;
		let changed = 0;
		let cost = 0;
		const work = async () => {
			while (pages.length && !this.stopped && errors.length < MOST_ERRORS) {
				try {
					const found = await this.askPage(id, pages.shift()!);
					if (!found) continue;
					read++;
					changed += found.count;
					cost += found.cost;
				} catch (e) {
					errors.push(errorMessage(e));
				}
				this.asking = { ...this.asking!, done: this.asking!.done + 1 };
			}
		};
		await Promise.all(Array.from({ length: AT_ONCE[id] }, work));
		this.asking = null;
		if (errors.length) toast.error(`${name} could not read every page`, { description: errors[0], duration: 10000 });
		const price = cost ? ` This cost about ${dollars(cost)}.` : "";
		if (read) toast.success(`${name} changed ${plural(changed, "place")}`, { description: `Check the spots before you save.${price}`, duration: 10000 });
	}

	stop() {
		this.stopped = true;
		for (const job of this.running) job.cancel();
	}

	private async askPage(reader: Reader["id"], page: number) {
		const items = this.on(page);
		const spots = this.spots.flatMap((spot, at) => (spot.page === page && !spot.done ? [at] : []));
		const job = api.readAgain(reader, this.id, {
			page,
			blocks: items.map(({ block }, at) => {
				const kind = kindOf(block.shape);
				return isWritten(block) ? { block: at + 1, type: kind, text: raw(block.text) } : { block: at + 1, type: kind === "table" ? kind : "picture", text: "" };
			}),
			spots: spots.map((at, number) => ({ spot: number + 1, rect: this.spots[at].rect, text: this.spots[at].text }))
		});
		this.running.add(job);
		const end = await job.result.finally(() => this.running.delete(job));
		if (end.event === "failed") throw end.message;
		return end.event === "done" ? { count: this.apply(page, items.map((item) => item.key), spots, end.result), cost: end.result.cost } : null;
	}

	private apply(page: number, keys: number[], spots: number[], { changes, added }: ReviewAnswer) {
		let count = 0;
		const start = () => {
			if (!count++) this.remember();
		};
		const note = (spot: number | null, text: string) => {
			const at = spots[(spot ?? 0) - 1];
			if (at !== undefined) this.spots = this.spots.with(at, { ...this.spots[at], text });
			return at === undefined ? NOWHERE : this.spots[at].rect;
		};
		for (const change of changes) {
			const at = this.place(keys[change.block - 1]);
			const block = this.items[at]?.block;
			const text = block && isWritten(block) ? replaced(block.text, change.old, change.new) : null;
			if (!text) continue;
			start();
			if (isBlank(text)) this.drop(at);
			else this.splice(at, 1, { key: this.items[at].key, block: { ...block, text: kindOf(block.shape).startsWith("heading-") ? plain(text) : text } });
			note(change.spot, change.new);
		}
		const last = new Map<number, number>();
		for (const { spot, after, type, text } of added) {
			const above = this.place(last.get(after) ?? keys[after - 1]);
			if (!text.trim() || (after && above < 0)) continue;
			start();
			const at = above < 0 ? this.opening(page) : above + 1;
			const shape = this.shape(at, type in KINDS ? (type as Kind) : "paragraph");
			const origins = [{ page, rect: note(spot, text) }];
			const [key] = this.splice(at, 0, { block: { shape, text: joined(written(text.trim())), large: false, boxed: false, id: null, origins } });
			last.set(after, key);
		}
		return count;
	}

	async save() {
		if (!this.data || !this.dirty || this.saving || this.asking) return !this.dirty;
		this.saving = true;
		try {
			const blocks = this.items.map((item) => item.from ?? item.block);
			const done = this.spots.flatMap((s, at) => (s.done ? [at] : []));
			const read = Object.fromEntries(this.spots.flatMap((s, at) => (s.text === this.saved.spots[at].text ? [] : [[at, s.text]])));
			await api.saveReview(this.id, { version: this.data.version, blocks, done, read });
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
