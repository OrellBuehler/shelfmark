import { mockInvoke } from "#lib/mock";
import { reviewImage } from "#lib/review/mock";
import type { Args, FileRef, PickOptions } from "./index";
import { session } from "./session.svelte";

export { onFileDrop, openUrl, toggleFullscreen } from "./web";

const DOWNLOADS = "/home/reader/Downloads";

export async function start() {
	session.signedIn();
}

export async function invoke<T>(op: string, args?: Args) {
	return (await mockInvoke(op, args)) as T;
}

export const command = invoke;

export async function startJob<E>(op: string, args: Args, onEvent: (e: E) => void) {
	return (await mockInvoke(op, { ...args, onEvent })) as number;
}

export function coverUrl() {
	return "";
}

export function bookUrl() {
	return "";
}

export function reviewUrl(id: number, kind: string, index: number) {
	return reviewImage(kind, index);
}

export function audioUrl() {
	return "";
}

export function fetchFile(url: string) {
	return fetch(url);
}

export async function pickFiles(options: PickOptions): Promise<FileRef[]> {
	if (options.multiple) return [`${DOWNLOADS}/New Arrival.epub`, `${DOWNLOADS}/Scan 0042.pdf`, `${DOWNLOADS}/notes.xyz`];
	const ext = options.filters?.[0]?.extensions[0] ?? "epub";
	return [`${DOWNLOADS}/${ext === "json" ? "AccountsSettings" : "Picked"}.${ext}`];
}

export async function pickFolder() {
	return `/home/reader/Libraries/Library ${Math.floor(Math.random() * 90 + 10)}`;
}

export async function stage(files: FileRef[]) {
	return files.map((f) => (typeof f === "string" ? f : f.name));
}
