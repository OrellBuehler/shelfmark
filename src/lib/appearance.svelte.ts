import { setMode, setTheme, theme, userPrefersMode } from "mode-watcher";
import { platform } from "#lib/platform";
import { session } from "#lib/platform/session.svelte";
import { cacheKey, loadPref, savePref } from "#lib/prefs-sync";

export const themes = [
	{ id: "spruce", name: "Spruce", hint: "Green and orange" },
	{ id: "cobalt", name: "Cobalt", hint: "Blue and coral" },
	{ id: "mulberry", name: "Mulberry", hint: "Berry and teal" },
	{ id: "amber", name: "Amber", hint: "The original colors" },
	{ id: "paper", name: "Paper", hint: "Warm and low contrast" },
	{ id: "eink", name: "E-ink", hint: "Black and white, no shadows" }
] as const;

export type ThemeId = (typeof themes)[number]["id"];
export type Mode = "light" | "dark" | "system";

export const defaultTheme: ThemeId = "spruce";

interface Synced {
	theme: ThemeId;
	mode: Mode;
	pages: boolean;
}

const KEY = "shelfmark.appearance";
const modes: Mode[] = ["light", "dark", "system"];
const isTheme = (v: unknown): v is ThemeId => themes.some((t) => t.id === v);

class Appearance {
	pages = $state(false);
	shared = $state(true);
	#started = false;
	#touched = false;

	get theme(): ThemeId {
		return isTheme(theme.current) ? theme.current : defaultTheme;
	}

	get mode(): Mode {
		return userPrefersMode.current;
	}

	get canShare() {
		return platform.kind === "web" && session.user !== null;
	}

	init() {
		if (this.#started) return;
		this.#started = true;
		try {
			const saved = JSON.parse(localStorage.getItem(cacheKey(KEY)) ?? "{}");
			this.pages = saved.pages === true;
			this.shared = saved.shared !== false;
		} catch {
			// storage unavailable
		}
		void loadPref<Partial<Synced>>("appearance").then((remote) => {
			if (!remote || !this.shared || this.#touched) return;
			if (isTheme(remote.theme)) setTheme(remote.theme);
			if (remote.mode && modes.includes(remote.mode)) setMode(remote.mode);
			this.pages = remote.pages === true;
			this.#store();
		});
	}

	setTheme(id: ThemeId) {
		setTheme(id);
		this.#save();
	}

	setMode(mode: Mode) {
		setMode(mode);
		this.#save();
	}

	setPages(on: boolean) {
		this.pages = on;
		this.#save();
	}

	setShared(on: boolean) {
		this.shared = on;
		this.#save();
	}

	#store() {
		try {
			localStorage.setItem(cacheKey(KEY), JSON.stringify({ pages: this.pages, shared: this.shared }));
		} catch {
			// storage unavailable
		}
	}

	#save() {
		this.#touched = true;
		this.#store();
		if (this.shared) savePref("appearance", { theme: this.theme, mode: this.mode, pages: this.pages } satisfies Synced);
	}
}

export const appearance = new Appearance();
