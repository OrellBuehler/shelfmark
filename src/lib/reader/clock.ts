import type { Span } from "./sync";

const MIN_SECONDS = 5;
const MAX_SECONDS = 120;
const SAME = 1e-6;

export class ReadingClock {
	#page: { since: number; from: number; to: number } | null = null;

	constructor(readonly done: (span: Span) => void) {}

	turn(from: number, to: number) {
		if (this.#page && Math.abs(from - this.#page.from) < SAME) return this.adjust(from, to);
		this.stop();
		this.#page = { since: Date.now(), from, to };
	}

	scroll(from: number, to: number) {
		const page = this.#page;
		const brief = page && Date.now() - page.since < MIN_SECONDS * 1000;
		if (!brief || from > page.to || to < page.from) return this.turn(from, to);
		page.from = Math.min(page.from, from);
		page.to = Math.max(page.to, to);
	}

	adjust(from: number, to: number) {
		if (this.#page) Object.assign(this.#page, { from, to });
		else this.turn(from, to);
	}

	stop() {
		const page = this.#page;
		this.#page = null;
		if (!page) return;
		const seconds = Math.min(MAX_SECONDS, Math.floor((Date.now() - page.since) / 1000));
		if (seconds >= MIN_SECONDS)
			this.done({ start: page.since, seconds, from: page.from, to: page.to });
	}
}
