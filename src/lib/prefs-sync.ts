import { platform } from "#lib/platform";
import { session } from "#lib/platform/session.svelte";

const SAVE_DELAY_MS = 1000;

const pending = new Map<string, { timer: ReturnType<typeof setTimeout>; run: () => Promise<unknown> }>();
const known = new Map<string, string>();
const ready = new Set<string>();
let all: Promise<Record<string, unknown> | null> | null = null;
let dropped = false;

function canonical(value: unknown) {
	return JSON.stringify(value, (_key, v) =>
		v && typeof v === "object" && !Array.isArray(v)
			? Object.fromEntries(Object.entries(v).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)))
			: v
	);
}

export function cacheKey(base: string) {
	return platform.kind === "web" && session.user ? `${base}:user:${session.user.id}` : base;
}

export async function loadPref<T>(key: string): Promise<T | null> {
	if (platform.kind !== "web") return null;
	all ??= platform.invoke<Record<string, unknown>>("get_prefs").catch(() => null);
	const prefs = await all;
	if (!prefs) {
		all = null;
		return null;
	}
	ready.add(key);
	const value = prefs[key] ?? null;
	if (value !== null) known.set(key, canonical(value));
	return value as T | null;
}

export function takeLegacyPref<T>(base: string): T | null {
	if (platform.kind !== "web" || !session.user) return null;
	try {
		const raw = localStorage.getItem(base);
		if (raw === null) return null;
		localStorage.removeItem(base);
		return JSON.parse(raw) as T;
	} catch {
		return null;
	}
}

export function savePref(key: string, value: unknown) {
	if (platform.kind !== "web" || dropped || !ready.has(key)) return;
	const json = canonical(value);
	const queued = pending.get(key);
	if (queued) {
		clearTimeout(queued.timer);
		pending.delete(key);
	}
	if (json === known.get(key)) return;
	const run = () => {
		pending.delete(key);
		known.set(key, json);
		return platform.invoke("set_prefs", { key, value: JSON.parse(json) }, { keepalive: true }).catch(() => known.delete(key));
	};
	pending.set(key, { timer: setTimeout(run, SAVE_DELAY_MS), run });
}

export function flushPrefs() {
	const queued = [...pending.values()];
	for (const { timer } of queued) clearTimeout(timer);
	return Promise.all(queued.map(({ run }) => run()));
}

export function dropPrefs() {
	dropped = true;
	for (const { timer } of pending.values()) clearTimeout(timer);
	pending.clear();
}

if (typeof document !== "undefined") {
	document.addEventListener("visibilitychange", () => {
		if (document.visibilityState === "hidden") void flushPrefs();
	});
}
