import type { BookId } from "./api";
import { http } from "./platform/web";
import type { ReaderSettings } from "./profiles";

export type ScreenKind = "sleep" | "browser" | "page" | "progress" | "status";

export interface CatalogueKey {
	name: string;
	from: string;
	to: string;
}

export interface DeviceDictionary {
	name: string;
	language: string | null;
	words: number | null;
	enabled: boolean;
	catalogue: CatalogueKey | null;
}

export interface Look {
	screen?: { width: number; height: number; scale: number; color: boolean; light: boolean; warmth: boolean } | null;
	settings?: ReaderSettings | null;
	sleep?: {
		container: "box" | "banner";
		position: number;
		alpha: number;
		around: "none" | "black" | "white";
		stretch: number | null;
		message: string | null;
	} | null;
	browser?: {
		columns: number;
		rows: number;
		lines: number | null;
		plainLines: number;
		title: string;
		mixed: boolean;
		progress: boolean;
	} | null;
	book?: {
		id: BookId | null;
		title: string;
		authors: string;
		series: string | null;
		pages: number | null;
		page: number | null;
		fraction: number | null;
		status: string | null;
	} | null;
	fonts?: string[] | null;
	dictionaries?: DeviceDictionary[] | null;
}

export interface Screenshot {
	at: number;
	width: number;
	height: number;
	sha256: string;
}

export interface Highlight {
	text: string;
	title: string | null;
	author: string | null;
}

export interface DeviceLook {
	at: number | null;
	look: Look | null;
	screens: Partial<Record<ScreenKind, Screenshot>>;
	highlight: Highlight | null;
}

export interface ShelfFile {
	path: string;
	size: number;
	modified: number;
	title: string | null;
	authors: string | null;
	series: string | null;
	seriesIndex: number | null;
	tags: string[];
	bookId: BookId | null;
	sent: boolean;
	fraction: number | null;
	status: string | null;
}

export interface Shelf {
	files: ShelfFile[];
	more: boolean;
}

export interface CatalogueEntry extends CatalogueKey {
	words: number | null;
	license: string | null;
}

export interface Catalogue {
	koreader: string | null;
	dictionaries: CatalogueEntry[];
}

export const look = {
	get: (device: number) => http<DeviceLook>("GET", `/api/account/devices/${device}/look`),
	shelf: (device: number) => http<Shelf>("GET", `/api/account/devices/${device}/shelf`),
	catalogue: (device: number) => http<Catalogue>("GET", `/api/account/devices/${device}/catalogue`),
	screen: (device: number, kind: ScreenKind, shot: Screenshot) => `/api/account/devices/${device}/screens/${kind}?v=${shot.sha256}`
};
