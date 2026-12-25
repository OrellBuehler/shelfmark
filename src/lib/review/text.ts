import type { Inline, InlineStyle } from "#lib/api";

export type Color = [number, number, number];

const isPage = (inline: Inline): inline is { page: number } => typeof inline === "object" && "page" in inline;
const isText = (inline: Inline): inline is { text: [string, InlineStyle] } => typeof inline === "object" && "text" in inline;

const same = (a: InlineStyle, b: InlineStyle) =>
	!a.bold === !b.bold && !a.italic === !b.italic && !a.code === !b.code && a.color === b.color && a.script === b.script;

export function joined(inlines: Inline[]) {
	const out: Inline[] = [];
	for (const inline of inlines) {
		const last = out.at(-1);
		if (last && isText(last) && isText(inline) && same(last.text[1], inline.text[1]))
			out[out.length - 1] = { text: [last.text[0] + inline.text[0], last.text[1]] };
		else if (!isText(inline) || inline.text[0]) out.push(inline);
	}
	return out;
}

export function plain(inlines: Inline[]) {
	return joined(inlines.map((inline) => (isText(inline) ? { text: [inline.text[0], {}] } : inline)));
}

export function pagesIn(inlines: Inline[]) {
	return inlines.filter(isPage);
}

export function lengthOf(inlines: Inline[]) {
	return inlines.reduce((sum, inline) => sum + (isText(inline) ? inline.text[0].length : 0), 0);
}

export function isBlank(inlines: Inline[]) {
	return !inlines.some((inline) => isText(inline) && inline.text[0].trim());
}

export function raw(inlines: Inline[]) {
	return inlines.map((inline) => (inline === "break" ? "\n" : isText(inline) ? inline.text[0] : "")).join("");
}

export function written(text: string, style: InlineStyle = {}): Inline[] {
	return text.split("\n").flatMap((line, at) => [...(at ? ["break" as const] : []), { text: [line, style] as [string, InlineStyle] }]);
}

export function replaced(inlines: Inline[], old: string, next: string) {
	const text = raw(inlines);
	const found = text.indexOf(old);
	if (!old || old === next || found < 0 || text.indexOf(old, found + 1) >= 0) return null;
	const shorter = Math.min(old.length, next.length);
	let head = 0;
	while (head < shorter && old[head] === next[head]) head++;
	let tail = 0;
	while (tail < shorter - head && old.at(-1 - tail) === next.at(-1 - tail)) tail++;
	const from = found + head;
	const to = found + old.length - tail;
	let fresh: string | null = next.slice(head, next.length - tail);
	const out: Inline[] = [];
	let at = 0;
	for (const inline of inlines) {
		if (inline === "break") {
			if (at < from || at >= to) out.push(inline);
			at++;
		} else if (isText(inline)) {
			const [own, style] = inline.text;
			out.push({ text: [own.slice(0, Math.max(0, from - at)), style] });
			if (fresh !== null && from <= at + own.length) {
				out.push(...written(fresh, style));
				fresh = null;
			}
			out.push({ text: [own.slice(Math.max(0, to - at)), style] });
			at += own.length;
		} else out.push(inline);
	}
	return joined(fresh ? [...out, ...written(fresh)] : out);
}

function wrap(tag: string, child: Node) {
	const element = document.createElement(tag);
	element.append(child);
	return element;
}

export function toNodes(inlines: Inline[], colors: Color[]) {
	const nodes = document.createDocumentFragment();
	for (const inline of inlines) {
		if (inline === "break") {
			nodes.append(document.createElement("br"));
		} else if (isPage(inline)) {
			const mark = wrap("span", document.createTextNode(String(inline.page)));
			mark.contentEditable = "false";
			mark.dataset.page = String(inline.page);
			mark.title = `Page ${inline.page} starts here`;
			nodes.append(mark);
		} else {
			const [text, style] = inline.text;
			let node: Node = document.createTextNode(text);
			if (style.color !== undefined && colors[style.color]) {
				const span = wrap("span", node);
				span.dataset.color = String(style.color);
				span.style.color = `rgb(${colors[style.color].join(" ")})`;
				node = span;
			}
			if (style.code) node = wrap("code", node);
			if (style.script) node = wrap(style.script === "raised" ? "sup" : "sub", node);
			if (style.italic) node = wrap("i", node);
			if (style.bold) node = wrap("b", node);
			nodes.append(node);
		}
	}
	return nodes;
}

function styled(element: HTMLElement, style: InlineStyle): InlineStyle {
	const { fontWeight, fontStyle } = element.style;
	const next = { ...style };
	if (/^(B|STRONG)$/.test(element.tagName)) next.bold = true;
	if (/^(I|EM)$/.test(element.tagName)) next.italic = true;
	if (element.tagName === "CODE") next.code = true;
	if (element.tagName === "SUP") next.script = "raised";
	if (element.tagName === "SUB") next.script = "lowered";
	if (fontWeight) next.bold = fontWeight === "bold" || Number(fontWeight) >= 600;
	if (fontStyle) next.italic = fontStyle === "italic";
	if (element.dataset.color) next.color = Number(element.dataset.color);
	return next;
}

function read(node: Node, style: InlineStyle, out: Inline[]) {
	for (const child of node.childNodes) {
		if (child instanceof Text) {
			for (const [at, line] of child.data.split("\n").entries()) {
				if (at) out.push("break");
				out.push({ text: [line.replace(/[\u00a0\t]/g, " "), style] });
			}
		} else if (!(child instanceof HTMLElement)) continue;
		else if (child.dataset.page) out.push({ page: Number(child.dataset.page) });
		else if (child.tagName === "BR") out.push("break");
		else read(child, styled(child, style), out);
	}
}

export function fromNodes(node: Node) {
	const out: Inline[] = [];
	read(node, {}, out);
	while (out.at(-1) === "break") out.pop();
	return joined(out);
}

function letters(text: string) {
	const places: number[] = [];
	let found = "";
	for (let at = 0; at < text.length; at++) {
		const letter = text[at].toLowerCase();
		if (!/[\p{L}\p{N}]/u.test(letter)) continue;
		found += letter[0];
		places.push(at);
	}
	return { found, places };
}

function walk(root: Node, visit: (node: Text) => boolean) {
	const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
	while (walker.nextNode()) {
		const node = walker.currentNode as Text;
		if (!node.parentElement?.dataset.page && visit(node)) return;
	}
}

export function rangeOf(root: Node, wanted: string) {
	const nodes: { node: Text; from: number }[] = [];
	let text = "";
	walk(root, (node) => {
		nodes.push({ node, from: text.length });
		text += node.data;
		return false;
	});
	const { found, places } = letters(text);
	const key = letters(wanted).found;
	const at = key ? found.indexOf(key) : -1;
	if (at < 0) return null;
	const range = document.createRange();
	const point = (place: number) => {
		const home = nodes.findLast(({ from }) => from <= place)!;
		return [home.node, place - home.from] as const;
	};
	range.setStart(...point(places[at]));
	const [node, offset] = point(places[at + key.length - 1]);
	range.setEnd(node, offset + 1);
	return range;
}

export function putCaret(root: HTMLElement, offset: number) {
	const range = document.createRange();
	range.selectNodeContents(root);
	range.collapse(offset <= 0);
	let left = offset;
	walk(root, (node) => {
		if (left > node.length) {
			left -= node.length;
			return false;
		}
		range.setStart(node, left);
		range.collapse(true);
		return true;
	});
	root.focus();
	getSelection()?.removeAllRanges();
	getSelection()?.addRange(range);
}

export function aroundCaret(root: HTMLElement) {
	const selection = getSelection();
	if (!selection?.rangeCount) return null;
	const caret = selection.getRangeAt(0);
	if (!root.contains(caret.startContainer) || !root.contains(caret.endContainer)) return null;
	const before = document.createRange();
	before.selectNodeContents(root);
	before.setEnd(caret.startContainer, caret.startOffset);
	const after = document.createRange();
	after.selectNodeContents(root);
	after.setStart(caret.endContainer, caret.endOffset);
	return { before: fromNodes(before.cloneContents()), after: fromNodes(after.cloneContents()), collapsed: caret.collapsed };
}
