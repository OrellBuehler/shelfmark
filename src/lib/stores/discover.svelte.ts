import { toast } from "svelte-sonner";
import { api, type DiscoverCountry, type DiscoverItem, type DiscoverMark, type ShelfInfo } from "#lib/api";
import { errorMessage } from "#lib/format";
import { lib } from "#lib/stores/library.svelte";

export type ShelfState =
	| { status: "loading" }
	| { status: "ready"; items: DiscoverItem[] }
	| { status: "error"; message: string };

export type DiscoverTab = "forYou" | "popular" | "wishlist";

export const TAB_LABELS: Record<DiscoverTab, string> = {
	forYou: "For you",
	popular: "Popular",
	wishlist: "Wishlist"
};

class DiscoverState {
	shelves = $state.raw<ShelfInfo[]>([]);
	shelfState = $state.raw<Record<string, ShelfState>>({});
	marked = $state.raw<DiscoverItem[]>([]);
	countries = $state.raw<DiscoverCountry[]>([]);
	tabPref = $state<DiscoverTab>("forYou");
	selected = $state.raw<DiscoverItem | null>(null);
	descriptions = $state.raw<Record<string, string | null>>({});
	failed = $state<string | null>(null);
	query = $state("");
	searched = $state<string | null>(null);
	results = $state.raw<ShelfState | null>(null);
	adding = $state<string | null>(null);

	wanted = $derived(this.marked.filter((i) => i.mark === "want" && i.owned === null));
	hidden = $derived(this.marked.filter((i) => i.mark === "hidden"));
	tabs = $derived<DiscoverTab[]>([
		...(["forYou", "popular"] as const).filter((g) => this.shelves.some((s) => s.group === g)),
		"wishlist"
	]);
	tab = $derived<DiscoverTab>(this.tabs.includes(this.tabPref) ? this.tabPref : this.tabs[0]);
	shown = $derived(this.shelves.filter((s) => s.group === this.tab));
	quiet = $derived(
		this.shown.length > 0 &&
			this.shown.every((s) => {
				const state = this.shelfState[s.id];
				return s.group === "forYou" && state?.status === "ready" && !state.items.length;
			})
	);
	country = $derived(this.countries.find((c) => c.code === lib.discoverCountry) ?? this.countries.find((c) => c.code === "us") ?? null);

	private generation = 0;
	private searches = 0;

	async load() {
		const mine = ++this.generation;
		const country = lib.discoverCountry;
		this.failed = null;
		this.shelfState = {};
		if (this.searched) void this.search(this.searched);
		try {
			const [shelves, marked] = await Promise.all([api.discoverShelves(lib.scope, country), api.wishlist(country)]);
			if (mine !== this.generation) return;
			this.shelves = shelves;
			this.marked = marked;
		} catch (e) {
			if (mine === this.generation) this.failed = errorMessage(e);
		}
		if (!this.countries.length) {
			api.discoverCountries().then(
				(c) => (this.countries = c),
				() => {}
			);
		}
	}

	async refreshMarks() {
		const mine = this.generation;
		const marked = await api.wishlist(lib.discoverCountry).catch(() => null);
		if (!marked || mine !== this.generation) return;
		this.marked = marked;
		this.selected = marked.find((i) => i.key === this.selected?.key) ?? this.selected;
	}

	async loadShelf(id: string, retry = false) {
		const state = this.shelfState[id];
		if (state && !(retry && state.status === "error")) return;
		const mine = this.generation;
		this.shelfState = { ...this.shelfState, [id]: { status: "loading" } };
		let next: ShelfState;
		try {
			next = { status: "ready", items: await api.discoverShelf(id, lib.scope, lib.discoverCountry) };
		} catch (e) {
			next = { status: "error", message: errorMessage(e) };
		}
		if (mine === this.generation) this.shelfState = { ...this.shelfState, [id]: next };
	}

	async search(text: string) {
		const wanted = text.trim();
		if (wanted.length < 2) return this.clearSearch();
		const mine = ++this.searches;
		this.searched = wanted;
		this.results = { status: "loading" };
		let next: ShelfState;
		try {
			next = { status: "ready", items: await api.discoverSearch(wanted, lib.scope, lib.discoverCountry) };
		} catch (e) {
			next = { status: "error", message: errorMessage(e) };
		}
		if (mine === this.searches) this.results = next;
	}

	clearSearch() {
		this.searches++;
		this.query = "";
		this.searched = null;
		this.results = null;
	}

	async add(item: DiscoverItem) {
		if (item.gutenbergId === null || this.adding) return;
		this.adding = item.key;
		try {
			const owned = await api.discoverAdd(item.gutenbergId);
			this.replace({ ...item, owned }, false);
			toast.success(`"${item.title}" was added to your library`);
			void lib.reload();
		} catch (e) {
			toast.error(`Could not add "${item.title}": ${errorMessage(e)}`);
		} finally {
			this.adding = null;
		}
	}

	private replace(next: DiscoverItem, dropHidden: boolean) {
		const swap = (items: DiscoverItem[]) => items.map((i) => (i.key === next.key ? next : i));
		const states: Record<string, ShelfState> = {};
		for (const [id, state] of Object.entries(this.shelfState)) {
			states[id] =
				state.status === "ready"
					? { status: "ready", items: swap(state.items).filter((i) => !dropHidden || i.mark !== "hidden") }
					: state;
		}
		this.shelfState = states;
		if (this.results?.status === "ready") this.results = { status: "ready", items: swap(this.results.items) };
		this.marked = swap(this.marked);
		if (this.selected?.key === next.key) this.selected = next;
	}

	select(item: DiscoverItem | null) {
		this.selected = item;
		if (item?.key.startsWith("ol:") && !item.description && !(item.key in this.descriptions)) void this.describe(item.key);
	}

	private async describe(key: string) {
		let text: string | null = null;
		try {
			text = await api.discoverDescription(key);
		} catch {
			return;
		}
		this.descriptions = { ...this.descriptions, [key]: text };
	}

	private apply(item: DiscoverItem, mark: DiscoverMark | null) {
		const next = { ...item, mark };
		this.replace(next, true);
		const rest = this.marked.filter((i) => i.key !== item.key);
		this.marked = mark ? [next, ...rest] : rest;
		if (mark === "hidden" && this.selected?.key === item.key && !this.searched) this.selected = null;
		return next;
	}

	async setMark(item: DiscoverItem, mark: DiscoverMark | null) {
		const before = { shelfState: this.shelfState, results: this.results, marked: this.marked, selected: this.selected };
		const was = item.mark;
		this.apply(item, mark);
		try {
			await api.wishlistSet(item, mark);
		} catch (e) {
			Object.assign(this, before);
			toast.error(`Could not update your list: ${errorMessage(e)}`);
			return;
		}
		if (mark === "hidden") {
			toast(`"${item.title}" won't be suggested again`, {
				action: { label: "Undo", onClick: () => void this.restore(item, was) }
			});
		}
	}

	private async restore(item: DiscoverItem, mark: DiscoverMark | null) {
		await this.setMark({ ...item, mark: "hidden" }, mark);
		this.shelfState = {};
	}
}

export const discover = new DiscoverState();
