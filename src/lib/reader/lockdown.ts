import type { FoliateBook } from "foliate-js/view.js";

const POLICY =
	"default-src 'none'; img-src blob: data:; style-src blob: data: 'unsafe-inline'; " +
	"font-src blob: data:; media-src blob: data:; base-uri 'none'; form-action 'none'";

const XHTML = "http://www.w3.org/1999/xhtml";
const PARSED: DOMParserSupportedType[] = ["text/html", "application/xhtml+xml", "image/svg+xml"];

const local = (url: string | null) => /^(blob|data):/i.test(url?.trim() ?? "");

function stylesheet(pi: ProcessingInstruction) {
	const pseudo = (name: string) => new RegExp(`\\b${name}\\s*=\\s*["']([^"']*)`, "i").exec(pi.data)?.[1];
	const type = pseudo("type")?.trim().toLowerCase();
	return pi.target === "xml-stylesheet" && (!type || type === "text/css") && local(pseudo("href") ?? null);
}

function lockDocument(doc: Document) {
	for (const node of Array.from(doc.childNodes))
		if (node.nodeType === Node.PROCESSING_INSTRUCTION_NODE && !stylesheet(node as ProcessingInstruction))
			node.remove();
	for (const el of Array.from(doc.getElementsByTagName("*"))) {
		const name = el.localName.toLowerCase();
		for (const attr of Array.from(el.attributes)) {
			const scripted = /^javascript:/i.test(attr.value.replace(/[\0-\x20]/g, ""));
			if (scripted || /^on/i.test(attr.localName) || name === "script" || name === "noscript")
				el.removeAttributeNode(attr);
		}
		if (name === "script" || name === "noscript") el.replaceChildren();
		else if (name === "meta" && /^\s*refresh\s*$/i.test(el.getAttribute("http-equiv") ?? ""))
			el.removeAttribute("http-equiv");
		else if (name === "link" && !local(el.getAttribute("href"))) el.removeAttribute("rel");
	}
	const root = doc.documentElement;
	if (!root) return;
	let head = root.firstElementChild;
	if (head?.namespaceURI !== XHTML || head.localName !== "head")
		head = root.insertBefore(doc.createElementNS(XHTML, "head"), root.firstChild);
	const meta = doc.createElementNS(XHTML, "meta");
	meta.setAttribute("http-equiv", "Content-Security-Policy");
	meta.setAttribute("content", POLICY);
	head.prepend(meta);
}

async function lockSection(src: unknown) {
	if (typeof src !== "string" || !src) return src;
	const blob = await (await fetch(src)).blob();
	const type = blob.type.split(";")[0].trim().toLowerCase() as DOMParserSupportedType;
	let locked = blob;
	if (PARSED.includes(type)) {
		const doc = new DOMParser().parseFromString(await blob.text(), type);
		lockDocument(doc);
		locked = new Blob([new XMLSerializer().serializeToString(doc)], { type });
	} else if (!type.startsWith("image/") || type.includes("xml")) {
		locked = new Blob([blob], { type: "text/plain" });
	}
	return URL.createObjectURL(locked);
}

export function lockBook(book: FoliateBook) {
	const releases = book.sections.map((section) => {
		const { load, unload } = section;
		let locked: Promise<unknown> | null = null;
		const release = () => {
			void locked?.then((url) => typeof url === "string" && URL.revokeObjectURL(url), () => {});
			locked = null;
		};
		section.load = () => (locked ??= Promise.resolve(load.call(section)).then(lockSection));
		section.unload = () => {
			release();
			unload?.call(section);
		};
		return release;
	});
	const destroy = book.destroy;
	book.destroy = () => {
		for (const release of releases) release();
		destroy?.call(book);
	};
}
