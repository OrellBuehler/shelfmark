import type { JobEvent } from "#lib/api";
import { browseFolder } from "#lib/components/library/FolderBrowser.svelte";
import { usePasskey } from "#lib/passkeys";
import { dropPrefs, flushPrefs } from "#lib/prefs-sync";
import type { Args, DropEvent, FileRef, InvokeOptions, PickOptions } from "./index";
import { CodeNeeded, session, type SessionInfo } from "./session.svelte";

const POLL_MS = 500;
const MAX_BACKOFF_MS = 8000;
const RECHECK_MS = 5000;
const FLUSH_WAIT_MS = 2000;
const OFFLINE = "Could not reach the Shelfmark server";
const GONE = "The server no longer knows about this job";
const NOT_RENEWED = "Your sign-in could not be renewed automatically. Reload the page to sign in again.";
const RELOADED = "shelfmark:reloaded";
const POST = { "X-Shelfmark": "1" };
const JSON_POST = { ...POST, "Content-Type": "application/json" };

let reloaded = false;
let reloading = false;
let checkedAt = 0;
let checking = false;

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const never = () => new Promise<void>(() => {});

function failure(status: number, statusText: string, text: string) {
	try {
		const body = JSON.parse(text);
		if (typeof body?.error === "string") return body.error;
	} catch {
		// not JSON
	}
	if (status === 413) return "The file is larger than the server accepts";
	return `The server answered ${status}${statusText ? ` ${statusText}` : ""}`;
}

function reload() {
	if (!reloading && !reloaded) {
		try {
			sessionStorage.setItem(RELOADED, "1");
			reloading = true;
			location.reload();
		} catch {
			// storage unavailable
		}
	}
	if (!reloading) session.error = NOT_RENEWED;
	return reloading;
}

function expired(seen: number) {
	if (session.proxy && seen === session.generation && reload()) return never();
	return session.expired(seen);
}

async function request(url: string, init?: RequestInit) {
	for (;;) {
		const seen = session.generation;
		let res: Response;
		try {
			res = await fetch(url, init);
		} catch {
			throw OFFLINE;
		}
		if (res.status !== 401) {
			reloaded = false;
			return res;
		}
		await expired(seen);
	}
}

async function fetchSession(): Promise<SessionInfo> {
	const res = await fetch("/api/session");
	return res.status === 401 ? { authenticated: false, auth: "proxy" } : await res.json();
}

function switched() {
	dropPrefs();
	location.reload();
}

function adopt(info: SessionInfo) {
	const user = info.authenticated ? info.user : null;
	if (!user) return;
	const previous = session.user;
	if (previous && previous.id !== user.id) return switched();
	if (!previous || previous.name !== user.name || previous.role !== user.role) session.user = user;
}

async function refreshUser() {
	const seen = session.generation;
	try {
		const info = await fetchSession();
		if (seen === session.generation) adopt(info);
	} catch {
		// offline
	}
}

async function recheck() {
	if (checking || !session.authenticated || Date.now() - checkedAt < RECHECK_MS) return;
	checking = true;
	checkedAt = Date.now();
	const seen = session.generation;
	try {
		const info = await fetchSession();
		if (seen !== session.generation) return;
		if (info.authenticated) adopt(info);
		else void expired(seen);
	} catch {
		// offline
	} finally {
		checking = false;
	}
}

export async function http<T>(method: string, url: string, body?: unknown, keepalive = false): Promise<T> {
	const res = await request(url, {
		method,
		headers: JSON_POST,
		body: body === undefined ? undefined : JSON.stringify(body),
		keepalive
	});
	const text = await res.text().catch(() => {
		throw OFFLINE;
	});
	if (res.status === 403) void refreshUser();
	if (!res.ok) throw failure(res.status, res.statusText, text);
	return (text ? JSON.parse(text) : null) as T;
}

export async function httpUpload<T>(url: string, body: Blob): Promise<T> {
	const res = await request(url, { method: "POST", headers: POST, body });
	const text = await res.text().catch(() => {
		throw OFFLINE;
	});
	if (!res.ok) throw failure(res.status, res.statusText, text);
	return (text ? JSON.parse(text) : null) as T;
}

export async function httpBlob(url: string, body: unknown): Promise<Blob> {
	const res = await request(url, { method: "POST", headers: JSON_POST, body: JSON.stringify(body) });
	if (!res.ok) throw failure(res.status, res.statusText, await res.text().catch(() => ""));
	return res.blob().catch(() => {
		throw OFFLINE;
	});
}

const post = <T>(url: string, body: unknown, keepalive = false) => http<T>("POST", url, body ?? {}, keepalive);

async function enter() {
	const previous = session.user;
	let info: SessionInfo;
	try {
		info = await fetchSession();
	} catch {
		throw OFFLINE;
	}
	if (!info.authenticated) throw "The server did not accept the sign-in";
	if (previous && info.user && previous.id !== info.user.id) return switched();
	session.apply(info);
	session.signedIn();
}

export async function start() {
	const block = (e: DragEvent) => {
		if (e.dataTransfer?.types.includes("Files")) e.preventDefault();
	};
	window.addEventListener("dragover", block);
	window.addEventListener("drop", block);
	document.addEventListener("visibilitychange", () => {
		if (document.visibilityState === "visible") void recheck();
	});
	window.addEventListener("focus", () => void recheck());
	try {
		reloaded = sessionStorage.getItem(RELOADED) !== null;
		sessionStorage.removeItem(RELOADED);
	} catch {
		// storage unavailable
	}
	session.hosted = true;
	try {
		const s = await fetchSession();
		session.apply(s);
		if (s.authenticated) session.signedIn();
		else if (session.proxy && reload()) return never();
	} catch {
		session.error = OFFLINE;
	}
}

function reason(text: string) {
	try {
		return JSON.parse(text)?.reason;
	} catch {
		return undefined;
	}
}

async function knock(url: string, body: unknown = {}) {
	let res: Response;
	try {
		res = await fetch(url, { method: "POST", headers: JSON_POST, body: JSON.stringify(body) });
	} catch {
		throw OFFLINE;
	}
	if (res.ok) return res;
	const text = await res.text();
	const message = failure(res.status, res.statusText, text);
	throw reason(text) === "code" ? new CodeNeeded(message) : message;
}

async function authenticate(url: string, body: unknown) {
	await knock(url, body);
	await enter();
}

export function login(name: string, password: string, code?: string) {
	return authenticate("/api/login", { name, password, code });
}

async function askForPasskey() {
	const { id, options } = await (await knock("/api/login/passkey/start")).json();
	const credential = await usePasskey(options);
	return credential && { id, credential };
}

export async function passkeyLogin() {
	const answer = await askForPasskey();
	if (answer) await authenticate("/api/login/passkey", answer);
}

export async function passkeyForApp(app: string): Promise<string | null> {
	const answer = await askForPasskey();
	return answer && (await (await knock("/api/login/app/passkey", { ...answer, app })).json()).code;
}

export function setup(code: string, name: string, password: string) {
	return authenticate("/api/setup", { code, name, password });
}

export async function logout() {
	await Promise.race([flushPrefs(), sleep(FLUSH_WAIT_MS)]);
	await fetch("/api/logout", { method: "POST", headers: POST }).catch(() => {});
	location.assign("/");
}

export function invoke<T>(op: string, args?: Args, options?: InvokeOptions) {
	return post<T>(`/api/rpc/${op}`, args, options?.keepalive);
}

export function command<T>(cmd: string): Promise<T> {
	return Promise.reject(`${cmd} is only available in the desktop app`);
}

export async function startJob<E>(op: string, args: Args, onEvent: (e: E) => void) {
	const { id } = await post<{ id: number }>(`/api/jobs/${op}`, args);
	void follow(id, op, onEvent as (e: JobEvent<unknown>) => void);
	return id;
}

async function follow(id: number, op: string, onEvent: (e: JobEvent<unknown>) => void) {
	let delay = POLL_MS;
	let last = "";
	for (;;) {
		await sleep(delay);
		let event: JobEvent<unknown> | null | undefined;
		try {
			const res = await request(`/api/jobs/${id}`);
			const job = res.ok ? ((await res.json()) as { op: string; event: JobEvent<unknown> | null }) : null;
			if (res.status === 404 || (job && job.op !== op)) return onEvent({ event: "failed", message: GONE });
			if (job) event = job.event;
		} catch {
			event = undefined;
		}
		if (event === undefined) {
			delay = Math.min(delay * 2, MAX_BACKOFF_MS);
			continue;
		}
		delay = POLL_MS;
		if (!event) continue;
		if (event.event !== "progress") return onEvent(event);
		const key = JSON.stringify(event);
		if (key !== last) {
			last = key;
			onEvent(event);
		}
	}
}

export function coverUrl(path: string) {
	return `/api/covers/${path}`;
}

export function bookUrl(id: number, format: string, download = false) {
	return `/api/books/${id}/${encodeURIComponent(format)}${download ? "?download" : ""}`;
}

export function reviewUrl(id: number, kind: string, index: number, version: string) {
	return `/api/books/${id}/review/${kind}/${index}?v=${version}`;
}

export function audioUrl(id: number, index: number) {
	return `/api/audiobooks/${id}/files/${index}`;
}

export function fetchFile(url: string) {
	return request(url);
}

export async function openUrl(url: string) {
	if (/^(https?:|mailto:)/i.test(url)) window.open(url, "_blank", "noopener,noreferrer");
}

export function pickFiles(options: PickOptions) {
	return new Promise<FileRef[]>((resolve) => {
		const input = document.createElement("input");
		input.type = "file";
		input.multiple = !!options.multiple;
		input.accept = (options.filters ?? []).flatMap((f) => f.extensions.map((e) => `.${e}`)).join(",");
		input.hidden = true;
		const done = (files: File[]) => {
			input.remove();
			resolve(files);
		};
		input.addEventListener("change", () => done([...(input.files ?? [])]));
		input.addEventListener("cancel", () => done([]));
		document.body.append(input);
		input.click();
	});
}

export function pickFolder(options: { title?: string }) {
	return browseFolder(options.title ?? "Choose a folder");
}

const PART = 32 * 1024 * 1024;
const RETRIES = [1000, 2000, 5000, 10000, 20000];

class Unreachable {}

function sendPart(
	method: string,
	url: string,
	name: string,
	body: Blob,
	seen: number,
	onProgress: (sent: number) => void,
	signal?: AbortSignal,
) {
	return new Promise<string | null>((resolve, reject) => {
		const xhr = new XMLHttpRequest();
		xhr.open(method, url);
		for (const [k, v] of Object.entries(POST)) xhr.setRequestHeader(k, v);
		xhr.setRequestHeader("Content-Type", "application/octet-stream");
		xhr.upload.onprogress = (e) => onProgress(e.loaded);
		const stop = () => xhr.abort();
		signal?.addEventListener("abort", stop, { once: true });
		xhr.onloadend = () => signal?.removeEventListener("abort", stop);
		xhr.onabort = () => reject("The upload was cancelled");
		xhr.onerror = () => {
			if (method === "PUT") return reject(new Unreachable());
			const failed = () => reject(`${name} may be larger than the server allows, or the Shelfmark server could not be reached`);
			fetch("/api/session")
				.then((res) => (res.status === 401 ? { authenticated: false } : (res.json() as Promise<{ authenticated: boolean }>)))
				.then((s) => (s.authenticated && seen === session.generation ? failed() : resolve(null)), failed);
		};
		xhr.onload = () => {
			if (xhr.status === 401) return resolve(null);
			if (method === "PUT" && [502, 503, 504].includes(xhr.status)) return reject(new Unreachable());
			if (xhr.status < 200 || xhr.status >= 300) return reject(failure(xhr.status, xhr.statusText, xhr.responseText));
			try {
				resolve((JSON.parse(xhr.responseText) as { token: string }).token);
			} catch {
				reject("The server sent an unexpected answer to the upload");
			}
		};
		if (signal?.aborted) return reject("The upload was cancelled");
		xhr.send(body);
	});
}

async function upload(file: File, onProgress: (sent: number) => void, signal?: AbortSignal) {
	let token = "";
	let from = 0;
	let failures = 0;
	do {
		const [method, url] = token
			? ["PUT", `/api/uploads/${token}?offset=${from}`]
			: ["POST", `/api/uploads?name=${encodeURIComponent(file.name)}`];
		const seen = session.generation;
		try {
			const answer = await sendPart(method, url, file.name, file.slice(from, from + PART), seen, (n) => onProgress(from + n), signal);
			if (answer === null) {
				await expired(seen);
				continue;
			}
			token = answer;
		} catch (e) {
			if (!(e instanceof Unreachable)) throw e;
			const pause = RETRIES[failures++];
			if (pause === undefined) throw `${file.name} could not be uploaded: the Shelfmark server could not be reached`;
			await new Promise((resolve) => setTimeout(resolve, pause));
			continue;
		}
		failures = 0;
		from += PART;
	} while (from < file.size);
	return token;
}

export async function stage(files: FileRef[], onProgress?: (sent: number, total: number) => void, signal?: AbortSignal) {
	const total = files.reduce((n, f) => n + (typeof f === "string" ? 0 : f.size), 0);
	let sent = 0;
	const out: string[] = [];
	for (const file of files) {
		if (typeof file === "string") {
			out.push(file);
			continue;
		}
		out.push(await upload(file, (n) => onProgress?.(sent + n, total), signal));
		sent += file.size;
		onProgress?.(sent, total);
	}
	return out;
}

export function onFileDrop(handler: (e: DropEvent) => void) {
	let depth = 0;
	const hasFiles = (e: DragEvent) => !!e.dataTransfer?.types.includes("Files");
	const over = (e: DragEvent) => {
		if (!hasFiles(e)) return;
		e.preventDefault();
		e.dataTransfer!.dropEffect = "copy";
		handler({ type: "over" });
	};
	const enter = (e: DragEvent) => {
		if (!hasFiles(e)) return;
		depth++;
		over(e);
	};
	const leave = (e: DragEvent) => {
		if (!hasFiles(e) || --depth > 0) return;
		depth = 0;
		handler({ type: "leave" });
	};
	const drop = (e: DragEvent) => {
		if (!hasFiles(e)) return;
		e.preventDefault();
		depth = 0;
		const files = Array.from(e.dataTransfer!.items)
			.filter((i) => i.kind === "file" && i.webkitGetAsEntry()?.isFile !== false)
			.map((i) => i.getAsFile())
			.filter((f): f is File => f !== null);
		handler({ type: "drop", files });
	};
	window.addEventListener("dragenter", enter);
	window.addEventListener("dragover", over);
	window.addEventListener("dragleave", leave);
	window.addEventListener("drop", drop);
	return () => {
		window.removeEventListener("dragenter", enter);
		window.removeEventListener("dragover", over);
		window.removeEventListener("dragleave", leave);
		window.removeEventListener("drop", drop);
	};
}

export async function toggleFullscreen() {
	if (document.fullscreenElement) {
		await document.exitFullscreen();
		return false;
	}
	await document.documentElement.requestFullscreen();
	return true;
}
