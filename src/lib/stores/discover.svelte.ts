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

	wanted = $derived(this.marked.filter((i) => i.mark === "want"));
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

	async load() {
		const mine = ++this.generation;
		const country = lib.discoverCountry;
		this.failed = null;
		this.shelfState = {};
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
		const states: Record<string, ShelfState> = {};
		for (const [id, state] of Object.entries(this.shelfState)) {
			states[id] =
				state.status === "ready"
					? { status: "ready", items: state.items.map((i) => (i.key === item.key ? next : i)).filter((i) => i.mark !== "hidden") }
					: state;
		}
		this.shelfState = states;
		const rest = this.marked.filter((i) => i.key !== item.key);
		this.marked = mark ? [next, ...rest] : rest;
		if (this.selected?.key === item.key) this.selected = mark === "hidden" ? null : next;
		return next;
	}

	async setMark(item: DiscoverItem, mark: DiscoverMark | null) {
		const before = { shelfState: this.shelfState, marked: this.marked, selected: this.selected };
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
