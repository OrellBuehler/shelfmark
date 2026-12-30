import type { View } from "foliate-js/view.js";

type Cfi = typeof import("foliate-js/epubcfi.js");

const MARK = "data-page-start";
const MEDIA = "img, svg, video, canvas, object, hr";
const UNBREAKABLE = "table, svg, math, ruby";

interface Ink {
	node: Node;
	offset: number;
}

const isMark = (node: Node) => node.nodeType === 1 && (node as Element).hasAttribute(MARK);

const skipMark = (node: Node) => (isMark(node) ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT);

export function ignoreMarks(view: View, cfi: Cfi) {
	const getCFI = view.getCFI.bind(view);
	view.getCFI = (index, range) =>
		range ? cfi.joinIndir(getCFI(index), cfi.fromRange(range, skipMark)) : getCFI(index);
	const resolveCFI = view.resolveCFI.bind(view);
	view.resolveCFI = (target) => {
		const { index } = resolveCFI(target);
		const parts = cfi.parse(target);
		("parent" in parts ? parts.parent : parts).shift();
		return { index, anchor: (doc) => cfi.toRange(doc, parts, skipMark) };
	};
}

function rangeOf(doc: Document, { node, offset }: Ink) {
	const range = doc.createRange();
	if (node.nodeType === 1) range.selectNode(node);
	else {
		range.setStart(node, offset);
		range.setEnd(node, offset + 1);
	}
	return range;
}

function rectOf(doc: Document, ink: Ink) {
	return Array.from(rangeOf(doc, ink).getClientRects()).find((r) => r.width > 0 && r.height > 0);
}

function walk(doc: Document, from: Node) {
	const walker = doc.createTreeWalker(
		doc.body,
		NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT,
		(node) => {
			if (node.nodeType === 3) return NodeFilter.FILTER_ACCEPT;
			const e = node as Element;
			if (e.matches("script, style")) return NodeFilter.FILTER_REJECT;
			return e.matches(MEDIA) ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_SKIP;
		}
	);
	walker.currentNode = from;
	return walker;
}

function inkFrom(doc: Document, { startContainer, startOffset }: Range): Ink | null {
	const child = startContainer.nodeType === 1 ? startContainer.childNodes[startOffset] : null;
	const from = child ?? startContainer;
	const walker = walk(doc, from);
	const starts = from.nodeType === 3 || (from as Element).matches(MEDIA);
	for (let node = starts ? from : walker.nextNode(); node; node = walker.nextNode()) {
		const begin = node === startContainer ? startOffset : 0;
		const skipped = node.nodeType === 3 ? (node.nodeValue ?? "").slice(begin).search(/\S/) : 0;
		const ink = { node, offset: begin + skipped };
		if (skipped >= 0 && rectOf(doc, ink)) return ink;
	}
	return null;
}

function inkBefore(doc: Document, { node, offset }: Ink): Ink | null {
	const walker = walk(doc, node);
	for (let at: Node | null = node; at; at = walker.previousNode()) {
		const text = (at.nodeValue ?? "").slice(0, at === node ? offset : undefined);
		const ink = { node: at, offset: at.nodeType === 3 ? text.trimEnd().length - 1 : 0 };
		if (ink.offset >= 0 && (at !== node || at.nodeType === 3) && rectOf(doc, ink)) return ink;
	}
	return null;
}

function wordStart({ node, offset }: Ink): Ink {
	if (node.nodeType !== 3 || !("Segmenter" in Intl)) return { node, offset };
	const words = new Intl.Segmenter(undefined, { granularity: "word" }).segment(node.nodeValue ?? "");
	return { node, offset: words.containing(offset)?.index ?? offset };
}

export class PageStart {
	#mark: HTMLElement | null = null;
	#ink: Ink | null = null;
	#shown = false;

	constructor(readonly view: View) {
		view.renderer.addEventListener("relocate", (e) => {
			if ((e as CustomEvent<{ reason?: string }>).detail.reason !== "anchor") this.#shown = false;
		});
		new ResizeObserver(() => void this.refit()).observe(view);
	}

	async show(target: string) {
		const { view } = this;
		const { renderer } = view;
		this.#clear();
		const at = view.resolveNavigation(target);
		const doc = renderer.getContents().find((c) => c.index === at?.index)?.doc;
		const range = doc && at?.anchor?.(doc);
		if (!range || !("startContainer" in range) || renderer.scrolled) return;
		if (doc.defaultView?.getComputedStyle(doc.body).writingMode !== "horizontal-tb") return;
		await doc.fonts.ready;
		if (!doc.defaultView) return;
		const found = inkFrom(doc, range);
		const ink = found && wordStart(found);
		const before = ink && inkBefore(doc, ink);
		if (!ink || !before || this.#starts(doc, ink, before)) return;
		if (!this.#insert(doc, ink, before)) return;
		this.#fit(doc);
		if (!this.#starts(doc, this.#ink!, before)) return this.#clear();
		renderer.render?.();
		await renderer.goTo?.({ index: at!.index, anchor: () => rangeOf(doc, this.#ink!) });
		this.#shown = true;
	}

	async refit() {
		if (!this.#mark) return;
		const { renderer } = this.view;
		const doc = this.#mark.ownerDocument;
		const shown = this.#shown && !renderer.scrolled;
		if (!doc.defaultView || !shown) return this.#clear();
		renderer.render?.();
		await doc.fonts.ready;
		if (!doc.defaultView || !this.#mark?.isConnected) return;
		this.#fit(doc);
		renderer.render?.();
	}

	trim(rects: Iterable<DOMRect>) {
		const space = this.#mark?.firstElementChild;
		if (!space) return [...rects];
		const gaps = Array.from(space.getClientRects());
		return Array.from(rects, (r) => {
			const gap = gaps.find((g) => r.left < g.right && r.right > g.left && r.bottom > g.top);
			return gap ? new DOMRect(r.left, r.top, r.width, Math.max(0, gap.top - r.top)) : r;
		}).filter((r) => r.height > 0);
	}

	#insert(doc: Document, { node, offset }: Ink, before: Ink) {
		const inside = before.node === node;
		let at = node;
		if (!inside)
			while (at.parentNode && at.parentNode !== doc.body && !at.parentNode.contains(before.node))
				at = at.parentNode;
		if (at.parentElement?.closest(UNBREAKABLE)) return false;
		if (inside) at = (node as Text).splitText(offset);
		const mark = doc.createElement("style");
		mark.setAttribute(MARK, "");
		mark.style.setProperty("display", "contents", "important");
		const space = doc.createElement("div");
		mark.append(space);
		at.parentNode!.insertBefore(mark, at);
		this.#mark = mark;
		this.#ink = inside ? { node: at, offset: 0 } : { node, offset };
		return true;
	}

	#fit(doc: Document) {
		const space = this.#mark!.firstElementChild as HTMLElement;
		const set = (height: number) => {
			space.style.cssText = `all: initial !important; display: block !important; height: ${height}px !important;`;
		};
		set(1);
		const rect = space.getBoundingClientRect();
		const { height } = doc.documentElement.getBoundingClientRect();
		set(Math.floor(height - rect.top) + this.#column(doc, rect).after * height);
	}

	#clear() {
		const parent = this.#mark?.parentNode;
		const doc = this.#mark?.ownerDocument;
		this.#mark?.remove();
		this.#mark = null;
		this.#ink = null;
		this.#shown = false;
		if (!parent || !doc?.defaultView) return;
		parent.normalize();
		this.view.renderer.render?.();
	}

	#column(doc: Document, rect: DOMRect) {
		const { renderer } = this.view;
		const columns = renderer.heads?.length || 1;
		const from =
			renderer.getAttribute("dir") === "rtl" ? doc.defaultView!.innerWidth - rect.right : rect.left;
		const column = Math.floor((from / (renderer.size || 1)) * columns);
		return { page: Math.floor(column / columns), after: columns - 1 - (column % columns) };
	}

	#starts(doc: Document, ink: Ink, before: Ink) {
		const here = rectOf(doc, ink);
		const last = rectOf(doc, before);
		if (!here || !last) return true;
		const at = this.#column(doc, here);
		if (this.#column(doc, last).page < at.page) return true;
		const first = at.after === (this.view.renderer.heads?.length || 1) - 1;
		return first && ink.node.nodeType === 3 && here.top < here.height;
	}
}
