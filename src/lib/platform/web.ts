import type { JobEvent } from "#lib/api";
import { browseFolder } from "#lib/components/library/FolderBrowser.svelte";
import type { Args, DropEvent, FileRef, PickOptions } from "./index";
import { session } from "./session.svelte";

const POLL_MS = 500;
const MAX_BACKOFF_MS = 8000;
const OFFLINE = "Could not reach the Shelfmark server";
const POST = { "X-Shelfmark": "1" };
const JSON_POST = { ...POST, "Content-Type": "application/json" };

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

function failure(status: number, statusText: string, text: string) {
	try {
		const body = JSON.parse(text);
		if (typeof body?.error === "string") return body.error;
	} catch {
		// not JSON
	}
	return `The server answered ${status}${statusText ? ` ${statusText}` : ""}`;
}

async function request(url: string, init?: RequestInit) {
	for (;;) {
		let res: Response;
		try {
			res = await fetch(url, init);
		} catch {
			throw OFFLINE;
		}
		if (res.status !== 401) return res;
		await session.expired();
	}
}

async function post<T>(url: string, body: unknown): Promise<T> {
	const res = await request(url, { method: "POST", headers: JSON_POST, body: JSON.stringify(body ?? {}) });
	const text = await res.text().catch(() => {
		throw OFFLINE;
	});
	if (!res.ok) throw failure(res.status, res.statusText, text);
	return (text ? JSON.parse(text) : null) as T;
}

export async function start() {
	try {
		const res = await fetch("/api/session");
		const s: { authenticated: boolean; version: string } = await res.json();
		session.version = s.version ?? "";
		if (s.authenticated) session.signedIn();
	} catch {
		session.error = OFFLINE;
	}
}

export async function login(password: string) {
	let res: Response;
	try {
		res = await fetch("/api/login", { method: "POST", headers: JSON_POST, body: JSON.stringify({ password }) });
	} catch {
		throw OFFLINE;
	}
	if (!res.ok) throw failure(res.status, res.statusText, await res.text());
	session.signedIn();
}

export async function logout() {
	await fetch("/api/logout", { method: "POST", headers: POST }).catch(() => {});
	location.assign("/");
}

export function invoke<T>(op: string, args?: Args) {
	return post<T>(`/api/rpc/${op}`, args);
}

export function command<T>(cmd: string): Promise<T> {
	return Promise.reject(`${cmd} is only available in the desktop app`);
}

export async function startJob<E>(op: string, args: Args, onEvent: (e: E) => void) {
	const { id } = await post<{ id: number }>(`/api/jobs/${op}`, args);
	void follow(id, onEvent as (e: JobEvent<unknown>) => void);
	return id;
}

async function follow(id: number, onEvent: (e: JobEvent<unknown>) => void) {
	let delay = POLL_MS;
	let last = "";
	for (;;) {
		await sleep(delay);
		let event: JobEvent<unknown> | null | undefined;
		try {
			const res = await request(`/api/jobs/${id}`);
			if (res.status === 404) return onEvent({ event: "failed", message: "The server no longer knows about this job" });
			if (res.ok) event = ((await res.json()) as { event: JobEvent<unknown> | null }).event;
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

export function audioUrl(id: number, index: number) {
	return `/api/audiobooks/${id}/files/${index}`;
}

export async function fetchFile(url: string) {
	for (;;) {
		const res = await fetch(url);
		if (res.status !== 401) return res;
		await session.expired();
	}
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

function upload(file: File, onProgress: (sent: number) => void) {
	return new Promise<string | null>((resolve, reject) => {
		const xhr = new XMLHttpRequest();
		xhr.open("POST", `/api/uploads?name=${encodeURIComponent(file.name)}`);
		for (const [k, v] of Object.entries(POST)) xhr.setRequestHeader(k, v);
		xhr.setRequestHeader("Content-Type", "application/octet-stream");
		xhr.upload.onprogress = (e) => onProgress(e.loaded);
		xhr.onerror = () => reject(OFFLINE);
		xhr.onload = () => {
			if (xhr.status === 401) return resolve(null);
			if (xhr.status < 200 || xhr.status >= 300) return reject(failure(xhr.status, xhr.statusText, xhr.responseText));
			try {
				resolve((JSON.parse(xhr.responseText) as { token: string }).token);
			} catch {
				reject("The server sent an unexpected answer to the upload");
			}
		};
		xhr.send(file);
	});
}

export async function stage(files: FileRef[], onProgress?: (sent: number, total: number) => void) {
	const total = files.reduce((n, f) => n + (typeof f === "string" ? 0 : f.size), 0);
	let sent = 0;
	const out: string[] = [];
	for (const file of files) {
		if (typeof file === "string") {
			out.push(file);
			continue;
		}
		for (;;) {
			const token = await upload(file, (n) => onProgress?.(sent + n, total));
			if (token !== null) {
				out.push(token);
				break;
			}
			await session.expired();
		}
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
