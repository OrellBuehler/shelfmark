import { toast } from "svelte-sonner";
import { api, type BookSummary, type ConverterStatus, type JobProgress } from "#lib/api";
import { errorMessage } from "#lib/format";
import { session } from "#lib/platform/session.svelte";

interface Conversion {
	id: number;
	title: string;
	progress: JobProgress | null;
	cancelling: boolean;
}

const NONE: ConverterStatus = { supported: false, downloadSize: 0 };

class ConverterState {
	status = $state.raw<ConverterStatus>(NONE);
	job = $state.raw<Conversion | null>(null);

	label = $derived.by(() => {
		if (!this.job) return "";
		if (this.job.cancelling) return "Cancelling the conversion";
		const p = this.job.progress;
		if (p?.phase === "downloading") return `Downloading text recognition ${Math.floor((p.done / p.total) * 100)}%`;
		if (p?.phase === "reading") return `Converting to EPUB, page ${Math.min(p.done + 1, p.total)} of ${p.total}`;
		return "Converting to EPUB";
	});

	private running: { cancel: () => void } | null = null;
	private token = 0;

	reset() {
		this.token++;
		this.running?.cancel();
		this.running = null;
		this.job = null;
	}

	async load() {
		if (!session.isAdmin) return;
		try {
			this.status = await api.converterStatus();
		} catch {
			this.status = NONE;
		}
	}

	can(book: Pick<BookSummary, "formats">) {
		return this.status.supported && session.isAdmin && book.formats.includes("PDF");
	}

	cancel() {
		if (!this.job || !this.running) return;
		this.job = { ...this.job, cancelling: true };
		this.running.cancel();
	}

	async convert(book: BookSummary, replace: boolean) {
		if (this.job) return false;
		const token = ++this.token;
		this.job = { id: book.id, title: book.title, progress: null, cancelling: false };
		const run = api.pdfToEpub(book.id, replace, (progress) => {
			if (token === this.token && this.job) this.job = { ...this.job, progress };
		});
		this.running = run;
		let done = false;
		try {
			const end = await run.result;
			if (token !== this.token) return false;
			done = end.event === "done";
			if (end.event === "failed") toast.error("Could not convert the PDF", { description: end.message, duration: 10000 });
			if (end.event === "cancelled") toast.info("Conversion cancelled");
		} catch (e) {
			if (token !== this.token) return false;
			toast.error("Could not convert the PDF", { description: errorMessage(e), duration: 10000 });
		}
		this.running = null;
		this.job = null;
		void this.load();
		return done;
	}
}

export const converter = new ConverterState();
