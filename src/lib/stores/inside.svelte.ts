import { api, type InsideBooks } from "#lib/api";
import { errorMessage } from "#lib/format";
import { lib } from "#lib/stores/library.svelte";

const LIMIT = 100;
const AGAIN = 2000;

class Inside {
	found = $state.raw<InsideBooks | null>(null);
	asked = $state("");
	failed = $state<string | null>(null);
	open = $state.raw<Set<number>>(new Set());
	count = $derived(this.found?.books.reduce((sum, found) => sum + found.passages.length, 0) ?? 0);
	scrollTop = 0;

	private library: string | undefined;
	private token = 0;
	private timer: ReturnType<typeof setTimeout> | undefined;

	search(query: string) {
		const library = lib.info?.path;
		clearTimeout(this.timer);
		if (query === this.asked && library === this.library && this.found && !this.found.left) return;
		this.timer = setTimeout(() => void this.#ask(query, library), this.found ? 300 : 0);
	}

	stop() {
		clearTimeout(this.timer);
		this.token++;
	}

	async #ask(query: string, library: string | undefined) {
		const token = ++this.token;
		try {
			const found = await api.searchInside(query, LIMIT);
			if (token !== this.token) return;
			if (query !== this.asked || library !== this.library) {
				this.scrollTop = 0;
				this.open = new Set();
			}
			this.found = found;
			this.asked = query;
			this.library = library;
			this.failed = null;
			if (found.left) this.timer = setTimeout(() => void this.#ask(query, library), AGAIN);
		} catch (e) {
			if (token === this.token) this.failed = errorMessage(e);
		}
	}

	expand(book: number) {
		this.open = new Set([...this.open, book]);
	}
}

export const inside = new Inside();
