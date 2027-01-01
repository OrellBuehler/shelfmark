import { baseName } from "#lib/format";
import { session } from "./session.svelte";

export type PlatformKind = "tauri" | "web" | "mock";
export type Args = Record<string, unknown>;
export type FileRef = string | File;
export type DropEvent = { type: "over" | "leave" } | { type: "drop"; files: FileRef[] };

export interface PickOptions {
	title?: string;
	multiple?: boolean;
	filters?: { name: string; extensions: string[] }[];
}

export interface InvokeOptions {
	keepalive?: boolean;
}

export interface Caps {
	devices: boolean;
	kindle: boolean;
	revealInFolder: boolean;
	openExternally: boolean;
	externalPlayer: boolean;
	updater: boolean;
	switchLibrary: boolean;
	nativePickers: boolean;
	signIn: boolean;
	accounts: boolean;
}

export interface Adapter {
	start(): Promise<void>;
	invoke<T>(op: string, args?: Args, options?: InvokeOptions): Promise<T>;
	command<T>(cmd: string, args?: Args): Promise<T>;
	startJob<E>(op: string, args: Args, onEvent: (e: E) => void): Promise<number>;
	coverUrl(path: string): string;
	bookUrl(id: number, format: string, download?: boolean): string;
	reviewUrl(id: number, kind: string, index: number, version: string): string;
	audioUrl(id: number, index: number): string;
	fetchFile(url: string): Promise<Response>;
	openUrl(url: string): Promise<void>;
	pickFiles(options: PickOptions): Promise<FileRef[]>;
	pickFolder(options: { title?: string }): Promise<string | null>;
	stage(files: FileRef[], onProgress?: (sent: number, total: number) => void, signal?: AbortSignal): Promise<string[]>;
	onFileDrop(handler: (e: DropEvent) => void): () => void;
	toggleFullscreen(): Promise<boolean>;
	login?(name: string, password: string, code?: string): Promise<void>;
	passkeyLogin?(): Promise<void>;
	setup?(code: string, name: string, password: string): Promise<void>;
	logout?(): Promise<void>;
}

const tauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
const mock = !tauri && import.meta.env.DEV && !import.meta.env.VITE_SHELFMARK_API;
const kind: PlatformKind = tauri ? "tauri" : mock ? "mock" : "web";
const local = kind !== "web";

const caps: Caps = {
	devices: local,
	kindle: !local,
	revealInFolder: local,
	openExternally: local,
	externalPlayer: local,
	updater: local,
	switchLibrary: local,
	nativePickers: local,
	get signIn() {
		return !local && !session.proxy;
	},
	accounts: !local
};

export const platform = {
	kind,
	caps,
	async init() {
		const adapter: Adapter = tauri
			? await import("./tauri")
			: import.meta.env.DEV && mock
				? await import("./mock")
				: await import("./web");
		Object.assign(platform, adapter);
		await adapter.start();
		session.ready = true;
	}
} as Adapter & { kind: PlatformKind; caps: Caps; init(): Promise<void> };

export function fileName(file: FileRef) {
	return typeof file === "string" ? baseName(file) : file.name;
}
