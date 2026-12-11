import { cacheKey, loadPref, savePref, takeLegacyPref } from "#lib/prefs-sync";

export type ThemeChoice = "auto" | "light" | "sepia" | "dark";
export type ThemeName = "light" | "sepia" | "dark";
export type FontChoice = "publisher" | "serif" | "sans" | "dyslexic";
export type Flow = "paginated" | "scrolled";
export type Zoom = "fit-page" | "fit-width";

export interface Prefs {
	theme: ThemeChoice;
	font: FontChoice;
	fontSize: number;
	lineHeight: number;
	margin: number;
	lineWidth: number;
	justify: boolean;
	hyphenate: boolean;
	flow: Flow;
	columns: 1 | 2;
	zoom: Zoom;
}

export const defaultPrefs: Prefs = {
	theme: "auto",
	font: "serif",
	fontSize: 19,
	lineHeight: 1.6,
	margin: 7,
	lineWidth: 680,
	justify: true,
	hyphenate: true,
	flow: "paginated",
	columns: 2,
	zoom: "fit-page"
};

export const limits = {
	fontSize: { min: 12, max: 36, step: 1 },
	lineHeight: { min: 1.2, max: 2.2, step: 0.05 },
	margin: { min: 2, max: 16, step: 1 },
	lineWidth: { min: 440, max: 1100, step: 20 }
};

const KEY = "shelfmark.reader.prefs";

function load(): Prefs | null {
	try {
		const raw = localStorage.getItem(cacheKey(KEY));
		if (raw) return { ...defaultPrefs, ...JSON.parse(raw) };
	} catch {
		// storage unavailable
	}
	return null;
}

function persist(value: Prefs) {
	try {
		localStorage.setItem(cacheKey(KEY), JSON.stringify(value));
	} catch {
		// storage unavailable
	}
	savePref("reader", value);
}

class PrefsStore {
	value = $state<Prefs>({ ...defaultPrefs });
	#started = false;
	#touched = false;

	init() {
		if (this.#started) return;
		this.#started = true;
		const cached = load();
		this.value = cached ?? { ...defaultPrefs };
		void loadPref<Partial<Prefs>>("reader").then((remote) => {
			if (!this.#touched) {
				const seed = remote && typeof remote === "object" ? remote : cached ? null : takeLegacyPref<Partial<Prefs>>(KEY);
				if (seed && typeof seed === "object") this.value = { ...defaultPrefs, ...seed };
			}
			persist(this.value);
		});
	}

	set<K extends keyof Prefs>(key: K, v: Prefs[K]) {
		this.#touched = true;
		this.value[key] = v;
		persist(this.value);
	}

	reset() {
		this.#touched = true;
		this.value = { ...defaultPrefs, theme: this.value.theme };
		persist(this.value);
	}
}

export const prefs = new PrefsStore();
