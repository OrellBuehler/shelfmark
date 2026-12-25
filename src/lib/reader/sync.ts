import {
	api,
	type Annotation,
	type BookId,
	type ReadAt,
	type ReadStatus,
	type SyncListening,
	type SyncPosition,
	type SyncQueue,
	type SyncSpan
} from "#lib/api";
import { cacheKey } from "#lib/prefs-sync";

const QUEUE = "shelfmark.reader.queue";
const DEVICE = "shelfmark.reader.device";
const SEND_DELAY_MS = 1000;
const RETRY_MS = 30_000;
const KEEPALIVE_BYTES = 60_000;
const MAX_SPANS = 5000;
const LIMITS = { positions: 100, spans: 500, annotations: 50, statuses: 100, listened: 100 };

export type Span = Pick<SyncSpan, "start" | "seconds" | "from" | "to">;

const KINDS = ["positions", "spans", "annotations", "statuses", "listened"] as const;

let timer: ReturnType<typeof setTimeout> | undefined;
let sending: Promise<boolean> | null = null;
let memory: SyncQueue | null = null;
let deviceId = "";

export function newId() {
	const bytes = crypto.getRandomValues(new Uint8Array(16));
	return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

function browserName() {
	const ua = navigator.userAgent;
	const browser =
		[
			["Edg", "Edge"],
			["OPR/", "Opera"],
			["SamsungBrowser", "Samsung Internet"],
			["Firefox", "Firefox"],
			["FxiOS", "Firefox"],
			["CriOS", "Chrome"],
			["Chrome", "Chrome"],
			["Safari", "Safari"]
		].find(([mark]) => ua.includes(mark))?.[1] ?? "Browser";
	const touchMac = ua.includes("Macintosh") && navigator.maxTouchPoints > 1;
	const system = touchMac
		? "iPad"
		: [
				["iPhone", "iPhone"],
				["iPad", "iPad"],
				["Android", "Android"],
				["Windows", "Windows"],
				["Macintosh", "Mac"],
				["CrOS", "Chromebook"],
				["Linux", "Linux"]
			].find(([mark]) => ua.includes(mark))?.[1];
	return system ? `${browser} on ${system}` : browser;
}

function device() {
	try {
		deviceId ||= localStorage.getItem(DEVICE) ?? "";
		if (!deviceId) localStorage.setItem(DEVICE, (deviceId = newId()));
	} catch {
		deviceId ||= newId();
	}
	return { id: deviceId, name: browserName() };
}

export const isOwn = (read: ReadAt) => read.source === `reader:${device().id}`;

function read(): SyncQueue {
	const empty: SyncQueue = { positions: [], spans: [], annotations: [], statuses: [], listened: [] };
	if (memory) return memory;
	try {
		return { ...empty, ...JSON.parse(localStorage.getItem(cacheKey(QUEUE)) ?? "{}") };
	} catch {
		return empty;
	}
}

function write(queue: SyncQueue) {
	try {
		if (KINDS.some((kind) => queue[kind].length))
			localStorage.setItem(cacheKey(QUEUE), JSON.stringify(queue));
		else localStorage.removeItem(cacheKey(QUEUE));
		memory = null;
	} catch {
		memory = queue;
	}
}

function later(ms = SEND_DELAY_MS) {
	clearTimeout(timer);
	timer = setTimeout(() => void send(), ms);
}

function change(edit: (queue: SyncQueue) => void) {
	const queue = read();
	edit(queue);
	write(queue);
	later();
}

export function addPosition(position: SyncPosition) {
	change((q) => {
		q.positions = q.positions.filter((p) => p.book !== position.book || p.format !== position.format);
		q.positions.push(position);
	});
}

export function addSpan(book: BookId, span: Span, pages: number | null) {
	change((q) => {
		q.spans.push({ id: newId(), book, pages, ...span });
		q.spans = q.spans.slice(-MAX_SPANS);
	});
}

export function addStatus(book: BookId, status: ReadStatus, rating: number | null = null) {
	change((q) => {
		q.statuses = q.statuses.filter((s) => s.book !== book);
		q.statuses.push({ book, status, rating, at: Date.now() });
	});
}

export function addListening(listening: SyncListening) {
	change((q) => {
		q.listened = q.listened.filter((l) => l.id !== listening.id);
		q.listened.push(listening);
	});
}

export function addAnnotation(a: Annotation, deleted = false) {
	change((q) => {
		q.annotations = q.annotations.filter((x) => x.id !== a.id);
		q.annotations.push({
			id: a.id,
			book: a.bookId,
			kind: a.kind,
			cfi: a.position.startsWith("epubcfi(") ? a.position : null,
			position: a.bookId < 0 ? Math.round(Number(a.position) * 1000) : null,
			text: a.text,
			note: a.note,
			color: a.color,
			chapter: a.chapter,
			created: a.created,
			updated: Date.now(),
			deleted
		});
	});
}

export async function send(leaving = false): Promise<boolean> {
	clearTimeout(timer);
	if (leaving) return deliver(true);
	sending ??= deliver(false).finally(() => (sending = null));
	return sending;
}

async function deliver(leaving: boolean): Promise<boolean> {
	for (;;) {
		const queue = read();
		if (!KINDS.some((kind) => queue[kind].length)) return true;
		const batch = {
			positions: queue.positions.slice(0, LIMITS.positions),
			spans: queue.spans.slice(0, LIMITS.spans),
			annotations: queue.annotations.slice(0, LIMITS.annotations),
			statuses: queue.statuses.slice(0, LIMITS.statuses),
			listened: queue.listened.slice(0, LIMITS.listened)
		};
		const size = JSON.stringify(batch).length;
		try {
			await api.sync(
				{ device: device(), sentAt: Date.now(), pull: false, ...batch },
				leaving && size < KEEPALIVE_BYTES
			);
		} catch (e) {
			console.warn("could not sync reading", e);
			later(RETRY_MS);
			return false;
		}
		const sent = new Set(KINDS.flatMap((kind) => batch[kind].map((entry) => JSON.stringify(entry))));
		const now = read();
		const left = <T>(entries: T[]) => entries.filter((entry) => !sent.has(JSON.stringify(entry)));
		write({
			positions: left(now.positions),
			spans: left(now.spans),
			annotations: left(now.annotations),
			statuses: left(now.statuses),
			listened: left(now.listened)
		});
		if (leaving) return true;
	}
}

export async function positions(book: BookId): Promise<ReadAt[]> {
	const sent = await send();
	const waiting = read().positions.findLast((p) => p.book === book);
	if (sent || !waiting) return api.readingPosition(book);
	return [{ ...waiting, source: `reader:${device().id}`, device: null, page: null }];
}

export async function heard(audiobook: number): Promise<number> {
	const sent = await send();
	const waiting = read().listened.findLast((l) => l.audiobook === audiobook);
	if (!sent && waiting) return waiting.position;
	return Number((await api.readingState(-audiobook))?.position) || 0;
}

export async function annotations(book: BookId): Promise<Annotation[]> {
	const found = new Map((await api.annotations(book)).map((a) => [a.id, a]));
	for (const a of read().annotations.filter((a) => a.book === book)) {
		const old = found.get(a.id);
		if (a.deleted) found.delete(a.id);
		else
			found.set(a.id, {
				id: a.id,
				bookId: a.book,
				kind: a.kind,
				position: a.cfi ?? (a.position === null ? old?.position : String(a.position / 1000)) ?? "",
				text: a.text,
				note: a.note,
				color: a.color,
				chapter: a.chapter,
				created: a.created,
				updated: new Date(a.updated).toISOString()
			});
	}
	return [...found.values()];
}

export function start() {
	window.addEventListener("online", () => void send());
	void send();
}
