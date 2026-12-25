import { Channel, convertFileSrc, invoke as tauriInvoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import { openUrl as openWithSystem } from "@tauri-apps/plugin-opener";
import type { Args, DropEvent, FileRef, PickOptions } from "./index";
import { session } from "./session.svelte";

export async function start() {
	session.signedIn();
}

export function invoke<T>(op: string, args?: Args) {
	return tauriInvoke<T>("rpc", { op, args: args ?? {} });
}

export function command<T>(cmd: string, args?: Args) {
	return tauriInvoke<T>(cmd, args);
}

export function startJob<E>(op: string, args: Args, onEvent: (e: E) => void) {
	const channel = new Channel<E>();
	channel.onmessage = onEvent;
	return tauriInvoke<number>("rpc_job", { op, args, onEvent: channel });
}

export function coverUrl(path: string) {
	return convertFileSrc(path, "cover");
}

export function bookUrl(id: number, format: string) {
	return convertFileSrc(`${id}/${format}`, "bookfile");
}

export function reviewUrl(id: number, kind: string, index: number, version: string) {
	return `${convertFileSrc(`${id}/review/${kind}/${index}`, "bookfile")}?v=${version}`;
}

export function audioUrl(id: number, index: number) {
	return convertFileSrc(`${id}/${index}`, "audiofile");
}

export function fetchFile(url: string) {
	return fetch(url);
}

export function openUrl(url: string) {
	return openWithSystem(url);
}

export async function pickFiles(options: PickOptions): Promise<FileRef[]> {
	const picked = await open({ multiple: !!options.multiple, directory: false, title: options.title, filters: options.filters });
	if (!picked) return [];
	return Array.isArray(picked) ? picked : [picked];
}

export async function pickFolder(options: { title?: string }) {
	const picked = await open({ directory: true, multiple: false, title: options.title });
	return typeof picked === "string" ? picked : null;
}

export async function stage(files: FileRef[]) {
	return files as string[];
}

export function onFileDrop(handler: (e: DropEvent) => void) {
	let unlisten: (() => void) | undefined;
	let disposed = false;
	getCurrentWebview()
		.onDragDropEvent((e) => {
			const p = e.payload;
			if (p.type === "enter" || p.type === "over") handler({ type: "over" });
			else if (p.type === "drop") handler({ type: "drop", files: p.paths });
			else handler({ type: "leave" });
		})
		.then((u) => (disposed ? u() : (unlisten = u)));
	return () => {
		disposed = true;
		unlisten?.();
	};
}

export async function toggleFullscreen() {
	const w = getCurrentWindow();
	const next = !(await w.isFullscreen());
	await w.setFullscreen(next);
	return next;
}
