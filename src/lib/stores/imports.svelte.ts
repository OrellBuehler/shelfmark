import { toast } from "svelte-sonner";
import { api, type AudiobookChapter, type BookSummary, type ImportedAudiobook, type ImportStatus, type JobProgress } from "#lib/api";
import { errorMessage, plural } from "#lib/format";
import { platform } from "#lib/platform";
import { session } from "#lib/platform/session.svelte";
import { player } from "#lib/stores/player.svelte";

type Kind = "add" | "convert" | "chapters";

interface Task {
	key: number;
	kind: Kind;
	title: string;
	uploaded: number | null;
	progress: JobProgress | null;
	cancelling: boolean;
	cancel: () => void;
}

interface Question {
	kind: "convert" | "chapters";
	id: number;
	title: string;
	chapters: number;
}

type Running = ReturnType<typeof api.audioFindChapters>;
type Begin = (change: (patch: Partial<Task>) => void, signal: AbortSignal) => Promise<Running> | Running;

const NONE: ImportStatus = { available: false, downloadSize: 0, folder: null };
const FAILED: Record<Kind, string> = {
	add: "Could not add the audiobook",
	convert: "Could not convert the audiobook",
	chapters: "Could not find the chapters"
};
const PHASES: Partial<Record<JobProgress["phase"], string>> = {
	waiting: "Waiting for another audiobook",
	copying: "Copying the audiobook",
	converting: "Converting to M4B",
	downloading: "Getting the speech recognition",
	reading: "Looking for pauses",
	listening: "Finding the chapters",
	finishing: "Adding to the library"
};

function extension(file: File) {
	return file.name.split(".").pop()?.toLowerCase() ?? "";
}

function outcome(r: ImportedAudiobook) {
	const found = plural(r.chapters, "chapter");
	const said = {
		file: `The file already had ${found}.`,
		ebook: `${found} found with the e-book.`,
		speech: `${found} found from the spoken headings.`,
		tracks: "No chapter headings were recognized, so every MP3 file is a chapter.",
		nothing: "No chapters were found. You can add them by hand."
	}[r.source];
	const unsure = r.unsure ? ` ${r.unsure === 1 ? "One start" : `${r.unsure} starts`} may be off.` : "";
	return r.problem ? `The chapters could not be searched: ${r.problem}` : said + unsure;
}

class ImportState {
	status = $state.raw<ImportStatus>(NONE);
	tasks = $state.raw<Task[]>([]);
	batches = $state.raw<File[][]>([]);
	question = $state.raw<Question | null>(null);
	editing = $state<number | null>(null);
	version = $state(0);

	onChanged: ((id: number) => unknown) | null = null;

	private next = 0;

	get uploading() {
		return this.tasks.some((t) => t.uploaded !== null);
	}

	reset() {
		for (const task of this.tasks) task.cancel();
		this.tasks = [];
		this.batches = [];
	}

	async load() {
		if (!session.isAdmin || platform.kind !== "web") return;
		try {
			this.status = await api.audioImportStatus();
		} catch {
			this.status = NONE;
		}
	}

	label(task: Task) {
		if (task.cancelling) return "Cancelling";
		if (task.uploaded !== null) return "Uploading the audiobook";
		return PHASES[task.progress?.phase ?? "waiting"] ?? "Working on the audiobook";
	}

	offer(files: File[]) {
		if (!this.status.available) {
			toast.error("This server can't add audiobooks", { description: "FFmpeg is missing on the server. The Docker image contains it." });
			return;
		}
		const tracks = files.filter((f) => extension(f) === "mp3");
		const byName = new Intl.Collator(undefined, { numeric: true });
		tracks.sort((a, b) => byName.compare(a.name, b.name));
		const whole = files.filter((f) => !tracks.includes(f)).map((f) => [f]);
		this.batches = [...this.batches, ...whole, ...(tracks.length ? [tracks] : [])];
	}

	skip() {
		this.batches = this.batches.slice(1);
	}

	add(files: File[], details: { title: string | null; authors: string[]; bookId: number | null }) {
		const title = details.title ?? files[0].name;
		void this.run("add", title, async (change, signal) => {
			const sent = (done: number, total: number) => change({ uploaded: done < total ? done / total : null });
			change({ uploaded: 0 });
			return api.audioImport(files, details, sent, (progress) => change({ progress }), signal);
		});
	}

	answer(deleteOriginals: boolean) {
		const asked = this.question;
		this.question = null;
		if (!asked) return;
		const { id, kind, title } = asked;
		void this.run(kind, title, (change) => {
			const progress = (progress: JobProgress) => change({ progress });
			return kind === "convert" ? api.audioConvert(id, deleteOriginals, progress) : api.audioFindChapters(id, progress);
		});
	}

	async save(id: number, chapters: AudiobookChapter[]) {
		try {
			await api.audioSetChapters(id, chapters);
		} catch (e) {
			toast.error("Could not save the chapters", { description: errorMessage(e) });
			return false;
		}
		this.version++;
		void player.renew(id);
		toast.success("Chapters saved");
		return true;
	}

	can(book: Pick<BookSummary, "audiobookId" | "audio">) {
		return this.status.available && session.isAdmin && book.audiobookId !== null && book.audio?.state === "present";
	}

	private async run(kind: Kind, title: string, begin: Begin) {
		const key = ++this.next;
		const stopper = new AbortController();
		let running: Running | null = null;
		const change = (patch: Partial<Task>) => (this.tasks = this.tasks.map((t) => (t.key === key ? { ...t, ...patch } : t)));
		const cancel = () => {
			change({ cancelling: true });
			stopper.abort();
			running?.cancel();
		};
		this.tasks = [...this.tasks, { key, kind, title, uploaded: null, progress: null, cancelling: false, cancel }];
		try {
			running = await begin(change, stopper.signal);
			if (stopper.signal.aborted) running.cancel();
			const end = await running.result;
			if (end.event === "done") await this.finished(kind, end.result);
			else if (end.event === "failed") toast.error(FAILED[kind], { description: end.message, duration: 15000 });
			else toast.info("Cancelled");
		} catch (e) {
			if (stopper.signal.aborted) toast.info("Cancelled");
			else toast.error(FAILED[kind], { description: errorMessage(e), duration: 15000 });
		}
		this.tasks = this.tasks.filter((t) => t.key !== key);
		void this.load();
	}

	private async finished(kind: Kind, r: ImportedAudiobook) {
		if (kind === "convert" && player.audiobookId === r.audiobookId) player.close();
		if (kind === "chapters") void player.renew(r.audiobookId);
		this.version++;
		await this.onChanged?.(r.audiobookId);
		const title = { add: `Added "${r.title}"`, convert: `Converted "${r.title}" to M4B`, chapters: `Found the chapters of "${r.title}"` }[kind];
		const good = !r.problem && !r.unsure && r.source !== "nothing" && r.source !== "tracks";
		const show = good ? toast.success : toast.warning;
		show(title, {
			description: outcome(r),
			duration: 20000,
			action: { label: good ? "Chapters" : "Check", onClick: () => (this.editing = r.audiobookId) }
		});
	}
}

export const imports = new ImportState();
