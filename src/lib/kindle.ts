import type { BookId } from "./api";
import { platform } from "./platform";
import { http, httpBlob } from "./platform/web";

export type ReaderKind = "kindle" | "koreader";

export interface DeviceState {
	battery: number | null;
	charging: boolean | null;
	model: string | null;
	koreader: string | null;
	plugin: number | null;
	free: number | null;
	total: number | null;
	wifi: string | null;
	books: number | null;
	firmware?: string | null;
	memory?: number | null;
	available?: number | null;
	used?: number | null;
	started?: number | null;
}

export interface SyncStep {
	name: string;
	ms: number;
	requests: number;
	sent: number;
	received: number;
	problems: string[];
}

export interface SyncBook {
	what: "received" | "failed" | "removed" | "progress" | "highlights" | "finished" | "rated" | "moved" | "linked";
	title: string;
	note: string | null;
}

export interface SyncDetail {
	ms: number | null;
	plugin: number | null;
	battery: number | null;
	steps: SyncStep[];
	books: SyncBook[];
}

export interface DeviceSync {
	at: number;
	ok: boolean;
	manual: boolean;
	received: number;
	removed: number;
	failed: number;
	error: string | null;
	detail?: SyncDetail;
}

export interface DeviceLog {
	koreader: string | null;
	plugin: string | null;
	at: number | null;
	crashes: { at: number; started: number | null; step: string | null; log: string | null }[];
}

export interface DeviceFile {
	path: string;
	size: number;
	modified: number;
	title: string | null;
	authors: string | null;
	bookId: BookId | null;
	bookTitle: string | null;
	source: "sent" | "matched" | null;
	unlinked: boolean;
	removing: boolean;
}

export interface DeviceFiles {
	reported: number | null;
	more: boolean;
	files: DeviceFile[];
}

export type RuleField = "series" | "author" | "tag";

export interface RuleMatch {
	field: RuleField;
	value: string;
}

export interface SendRules {
	match: RuleMatch[];
	keep: number | null;
}

export interface KindleDevice {
	id: number;
	target: string;
	name: string;
	kind: ReaderKind;
	lastSeen: number | null;
	state: DeviceState | null;
	stateAt: number | null;
	auto: boolean;
	removeFinished: boolean;
	books: number;
	files?: number | null;
	filesAt?: number | null;
	lastSync?: DeviceSync | null;
	lastCrash?: number | null;
	rules?: SendRules | null;
}

export interface KindleQueued {
	target: string;
	bookId: BookId;
	title: string;
	authors: string[];
	queued: string;
	delivered: string | null;
	error: string | null;
	onDevice: boolean;
	removing: boolean;
}

export interface KindleStatus {
	smtp: boolean;
	sender: string | null;
	email: { address: string; auto: boolean; rules?: SendRules | null } | null;
	devices: KindleDevice[];
	queue: KindleQueued[];
}

export interface DayRead {
	day: number;
	date: string;
	seconds: number;
	pages: number;
}

export type GoalKind = "booksYear" | "secondsMonth" | "secondsDay" | "pagesDay" | "daysWeek";

export interface ReadingStats {
	seconds: number;
	pages: number;
	listened: number;
	streak: number;
	longestStreak: number;
	goalStreak: number;
	today: number;
	days: (DayRead & { listened: number; met: boolean | null })[];
	goals: Record<GoalKind, number>;
	progress: {
		today: { seconds: number; pages: number };
		week: { days: number; seconds: number };
		month: { seconds: number };
		year: { seconds: number; books: number };
	};
	months: { month: string; seconds: number; pages: number; listened: number; days: number }[];
	devices: { device: string | null; seconds: number; pages: number; recent: number; last: string }[];
	years: { year: number; seconds: number; pages: number; listened: number; days: number; books: number }[];
	finished: { bookId: BookId; title: string | null; authors: string[] | null; date: string }[];
	books: { bookId: BookId; title: string; seconds: number; pages: number }[];
	audiobooks: { audiobookId: number; title: string; listened: number }[];
}

export interface NewDevice {
	id: number;
	name: string;
	kind: ReaderKind;
	token: string;
}

export interface KindleTarget {
	target: string;
	label: string;
}

export const EMAIL = "email";

export function targets(status: KindleStatus): KindleTarget[] {
	return [
		...(status.email ? [{ target: EMAIL, label: `Email to ${status.email.address}` }] : []),
		...status.devices.map((d) => ({ target: d.target, label: d.name }))
	];
}

export const kindle = {
	status: () => platform.invoke<KindleStatus>("kindle_status"),
	stats: () => platform.invoke<ReadingStats>("reading_stats", { offset: -new Date().getTimezoneOffset() }),
	setGoals: (goals: Partial<Record<GoalKind, number>>) => platform.invoke<Record<GoalKind, number>>("set_reading_goals", { goals }),
	setEmail: (address: string | null, auto: boolean) => platform.invoke<null>("kindle_set_email", { address, auto }),
	testEmail: () => platform.invoke<null>("kindle_test_email"),
	setAuto: (target: string, auto: boolean) => platform.invoke<null>("kindle_set_auto", { target, auto }),
	send: (ids: BookId[], target: string) => platform.invoke<number>("kindle_send", { ids, target }),
	remove: (target: string, bookId: BookId) => platform.invoke<null>("kindle_remove", { target, bookId }),
	setRemoveFinished: (target: string, on: boolean) => platform.invoke<null>("kindle_set_remove_finished", { target, on }),
	removeFromDevice: (target: string, bookId: BookId) => platform.invoke<null>("kindle_remove_from_device", { target, bookId }),
	setRules: (target: string, rules: SendRules | null) => platform.invoke<null>("kindle_set_rules", { target, rules }),
	deviceFiles: (target: string) => platform.invoke<DeviceFiles>("kindle_device_files", { target }),
	removeFiles: (target: string, paths: string[], remove: boolean) => platform.invoke<number>("kindle_remove_files", { target, paths, remove }),
	linkFile: (target: string, path: string, link: boolean) => platform.invoke<null>("kindle_link_file", { target, path, link }),
	plugin: () => http<{ version: number }>("GET", "/api/account/devices/plugin"),
	addDevice: (name: string, kind: ReaderKind) => http<NewDevice>("POST", "/api/account/devices", { name, kind }),
	removeDevice: (id: number) => http<null>("DELETE", `/api/account/devices/${id}`),
	renameDevice: (id: number, name: string) => http<null>("PATCH", `/api/account/devices/${id}`, { name }),
	newToken: (id: number) => http<NewDevice>("POST", `/api/account/devices/${id}/token`),
	syncs: (id: number) => http<{ syncs: DeviceSync[] }>("GET", `/api/account/devices/${id}/syncs`),
	log: (id: number) => http<DeviceLog>("GET", `/api/account/devices/${id}/log`),
	client: (token: string, kind: ReaderKind) => httpBlob("/api/account/devices/client", { server: location.origin, token, kind })
};

export function save(blob: Blob, name: string) {
	const url = URL.createObjectURL(blob);
	const link = document.createElement("a");
	link.href = url;
	link.download = name;
	document.body.append(link);
	link.click();
	link.remove();
	setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
