import { toast } from "svelte-sonner";
import { api, type AudibleDownloadResult, type DownloadPhase, type DownloadTarget, type JobEnd, type JobProgress } from "#lib/api";
import { errorMessage, plural } from "#lib/format";
import { session } from "#lib/platform/session.svelte";
import { audible } from "#lib/stores/audible.svelte";
import { audio } from "#lib/stores/audio.svelte";

export type DownloadState = "queued" | "running" | "done" | "failed";

export interface DownloadTitle {
	id: number;
	title: string;
}

export interface DownloadItem extends DownloadTitle {
	state: DownloadState;
	message: string | null;
}

interface Run {
	total: number;
	finished: number;
	done: number;
	failed: { title: string; message: string }[];
	skipped: number;
	throttled: boolean;
	streak: number;
	broken: boolean;
}

const NO_TARGET: DownloadTarget = { rootId: null, path: null, choices: [] };
const NO_FOLDER = "No download folder";

const NO_FOLDER_HELP = 'Turn on "Shelfmark may add files here" for an audiobook location in Settings.';
const NO_FOLDER_TOAST = 'Turn on "Shelfmark may add files here" for an audiobook location in Settings, then try again.';
const NO_FOLDER_MEMBER = "Downloads need a folder to go to. Ask an admin to set one up.";
const THROTTLED = "Audible is limiting downloads for this account. Try again later.";
const LIMITED = "Audible is limiting downloads";
const NOT_STARTED = "Not started: the previous downloads failed. Fix the problem and try again.";
const MAX_FAILED_IN_A_ROW = 3;
const LINES = { description: "whitespace-pre-line" };
const REPORT = "downloads-report";

const PHASES: Record<DownloadPhase, string> = {
	license: "Contacting Audible",
	downloading: "Downloading",
	decrypting: "Converting to M4B",
	finishing: "Finishing up"
};

export function phaseLabel(p: JobProgress | null) {
	return p && p.phase in PHASES ? PHASES[p.phase as DownloadPhase] : "Starting";
}

function newRun(total: number): Run {
	return { total, finished: 0, done: 0, failed: [], skipped: 0, throttled: false, streak: 0, broken: false };
}

function list(failed: Run["failed"]) {
	const shown = failed.slice(0, 3).map((f) => `${f.title}: ${f.message}`);
	if (failed.length > shown.length) shown.push(`and ${failed.length - shown.length} more`);
	return shown.join("\n");
}

function report(run: Run, cancelled: boolean, target: DownloadTarget) {
	const failures = list(run.failed);
	if (run.throttled) {
		const lines = [];
		if (run.done) lines.push(`Downloaded ${plural(run.done, "audiobook")}.`);
		const rest = run.skipped ? ` ${plural(run.skipped, "title")} ${run.skipped === 1 ? "was" : "were"} not attempted.` : "";
		const limit = run.failed.find((f) => f.message.startsWith(LIMITED));
		lines.push(limit ? `${limit.message}${rest}` : `Audible is limiting downloads for this account for now.${rest} Try again later.`);
		const others = list(run.failed.filter((f) => !f.message.includes(LIMITED)));
		if (others) lines.push(others);
		return toast.warning("Downloads stopped", { id: REPORT, description: lines.join("\n"), classes: LINES, duration: 15000 });
	}
	if (run.broken) {
		const lines = [];
		if (run.done) lines.push(`Downloaded ${plural(run.done, "audiobook")}.`);
		const rest = run.skipped ? ` ${plural(run.skipped, "title")} ${run.skipped === 1 ? "was" : "were"} not started.` : "";
		lines.push(`${MAX_FAILED_IN_A_ROW} downloads in a row failed.${rest} Fix the problem and try again.`);
		if (failures) lines.push(failures);
		return toast.warning("Downloads stopped", { id: REPORT, description: lines.join("\n"), classes: LINES, duration: 15000 });
	}
	if (cancelled) {
		return toast.info(run.done ? `Downloads cancelled after ${plural(run.done, "audiobook")}` : "Downloads cancelled", {
			id: REPORT,
			description: failures || undefined,
			classes: LINES
		});
	}
	if (run.failed.length && run.done) {
		return toast.warning(`Downloaded ${run.done.toLocaleString()} of ${plural(run.done + run.failed.length, "audiobook")}`, {
			id: REPORT,
			description: failures,
			classes: LINES,
			duration: 10000
		});
	}
	if (run.failed.length) {
		return toast.error(run.failed.length === 1 ? "Could not download the audiobook" : `Could not download ${plural(run.failed.length, "audiobook")}`, {
			id: REPORT,
			description: failures,
			classes: LINES,
			duration: 10000
		});
	}
	if (run.done) {
		const where = target.choices.find((c) => c.rootId === target.rootId)?.label;
		toast.success(`Downloaded ${plural(run.done, "audiobook")}`, { id: REPORT, description: where ? `Saved to ${where}` : undefined });
	}
}

class DownloadsState {
	items = $state.raw<DownloadItem[]>([]);
	progress = $state.raw<JobProgress | null>(null);
	run = $state.raw<Run | null>(null);
	cancelling = $state(false);
	target = $state.raw<DownloadTarget>(NO_TARGET);
	targetKnown = $state(false);

	byId = $derived(new Map(this.items.map((i) => [i.id, i])));
	current = $derived(this.items.find((i) => i.state === "running") ?? null);
	queued = $derived(this.items.filter((i) => i.state === "queued"));
	failed = $derived(this.items.filter((i) => i.state === "failed"));
	finished = $derived(this.items.filter((i) => i.state === "done"));
	busy = $derived(this.current !== null || this.queued.length > 0);
	visible = $derived(this.busy || this.failed.length > 0);
	folder = $derived(this.target.choices.find((c) => c.rootId === this.target.rootId)?.label ?? null);
	total = $derived(this.run?.total ?? 0);
	position = $derived(this.run ? Math.min(this.run.finished + 1, this.run.total) : 0);
	percent = $derived.by(() => {
		const p = this.progress;
		if (!p || p.phase === "license" || p.phase === "finishing" || !p.total) return null;
		return Math.min(100, Math.round((p.done / p.total) * 100));
	});

	openSettings: (() => void) | null = null;

	private running: { cancel: () => void } | null = null;
	private token = 0;

	reset() {
		this.token++;
		this.running?.cancel();
		this.running = null;
		this.items = [];
		this.progress = null;
		this.run = null;
		this.cancelling = false;
		this.target = NO_TARGET;
		this.targetKnown = false;
	}

	async loadTarget() {
		try {
			this.target = await api.audibleDownloadTarget();
			this.targetKnown = true;
		} catch (e) {
			toast.error(`Could not load the download folder: ${errorMessage(e)}`);
		}
	}

	async setTarget(rootId: number) {
		try {
			this.target = await api.audibleSetDownloadTarget(rootId);
			this.targetKnown = true;
		} catch (e) {
			toast.error(`Could not change the download folder: ${errorMessage(e)}`);
			await this.loadTarget();
		}
	}

	dismissReport() {
		toast.dismiss(REPORT);
	}

	async add(titles: DownloadTitle[]) {
		if (!titles.length) return;
		this.dismissReport();
		if (!this.running) {
			try {
				this.target = await api.audibleDownloadTarget();
				this.targetKnown = true;
			} catch (e) {
				return toast.error(`Could not start the download: ${errorMessage(e)}`);
			}
			if (this.target.rootId === null) return this.noFolder();
		}
		const fresh = [...new Map(titles.map((t) => [t.id, t])).values()].filter((t) => {
			const state = this.byId.get(t.id)?.state;
			return state !== "queued" && state !== "running";
		});
		if (!fresh.length) return;
		const ids = new Set(fresh.map((t) => t.id));
		this.items = [
			...this.items.filter((i) => !ids.has(i.id)),
			...fresh.map((t): DownloadItem => ({ id: t.id, title: t.title, state: "queued", message: null }))
		];
		this.run = this.run ? { ...this.run, total: this.run.total + fresh.length } : newRun(fresh.length);
		this.pump();
	}

	retry(id: number) {
		const item = this.byId.get(id);
		if (item?.state === "failed") void this.add([{ id, title: item.title }]);
	}

	retryAll() {
		void this.add(this.failed.map((i) => ({ id: i.id, title: i.title })));
	}

	dismiss(id?: number) {
		this.items = this.items.filter((i) => i.state !== "failed" || (id !== undefined && i.id !== id));
	}

	remove(id: number) {
		if (this.byId.get(id)?.state !== "queued") return;
		this.items = this.items.filter((i) => i.id !== id);
		if (this.run) this.run = { ...this.run, total: this.run.total - 1 };
	}

	cancel() {
		if (!this.running || this.cancelling) return;
		this.cancelling = true;
		this.items = this.items.filter((i) => i.state !== "queued");
		this.running.cancel();
	}

	private noFolder() {
		toast.error("No download folder", {
			id: "download-no-folder",
			description: session.isAdmin ? NO_FOLDER_TOAST : NO_FOLDER_MEMBER,
			duration: 10000,
			action: this.openSettings && session.isAdmin ? { label: "Open settings", onClick: () => this.openSettings?.() } : undefined
		});
	}

	private mark(id: number, state: DownloadState, message: string | null = null) {
		this.items = this.items.map((i) => (i.id === id ? { ...i, state, message } : i));
	}

	private pump() {
		if (this.running) return;
		const next = this.items.find((i) => i.state === "queued");
		if (!next) return this.settle(false);
		this.run ??= newRun(this.queued.length);
		this.begin(next);
	}

	private begin(item: DownloadItem) {
		const token = this.token;
		this.mark(item.id, "running");
		this.progress = null;
		const job = api.audibleDownload([item.id], (progress) => {
			if (token === this.token) this.progress = progress;
		});
		this.running = job;
		job.result.then(
			(end) => this.end(token, item, end),
			(e) => this.refuse(token, item, e)
		);
	}

	private async end(token: number, item: DownloadItem, end: JobEnd<AudibleDownloadResult>) {
		if (token !== this.token) return;
		if (end.event === "failed" && end.message.startsWith(NO_FOLDER)) return this.refuse(token, item, end.message);
		this.running = null;
		this.progress = null;
		const run = this.run ?? newRun(1);
		let cancelled = this.cancelling || end.event === "cancelled";
		this.cancelling = false;
		let throttled = false;
		if (end.event === "failed") {
			this.mark(item.id, "failed", end.message);
			run.failed.push({ title: item.title, message: end.message });
			run.finished++;
			if (!cancelled) run.streak++;
		} else if (end.event === "done") {
			const r = end.result;
			const failure = r.failed.find((f) => f.audiobookId === item.id) ?? r.failed[0];
			throttled = r.throttled;
			cancelled ||= r.cancelled;
			if (failure) {
				this.mark(item.id, "failed", failure.message);
				run.failed.push({ title: item.title, message: failure.message });
				run.finished++;
				if (!cancelled) run.streak++;
			} else if (r.done > 0 || (!r.throttled && !r.cancelled)) {
				this.mark(item.id, "done");
				run.done++;
				run.finished++;
				run.streak = 0;
			} else if (r.throttled) {
				this.mark(item.id, "failed", THROTTLED);
				run.skipped++;
				run.finished++;
			} else {
				this.items = this.items.filter((i) => i.id !== item.id);
			}
		} else {
			this.items = this.items.filter((i) => i.id !== item.id);
		}
		if (throttled) {
			const rest = this.queued.length;
			this.items = this.items.map((i): DownloadItem => (i.state === "queued" ? { ...i, state: "failed", message: THROTTLED } : i));
			run.skipped += rest;
			run.finished += rest;
			run.throttled = true;
		}
		if (!throttled && !cancelled && run.streak >= MAX_FAILED_IN_A_ROW && this.queued.length) {
			const rest = this.queued.length;
			this.items = this.items.map((i): DownloadItem => (i.state === "queued" ? { ...i, state: "failed", message: NOT_STARTED } : i));
			run.skipped += rest;
			run.finished += rest;
			run.broken = true;
		}
		this.run = { ...run };
		if (cancelled && !throttled) this.settle(true);
		await Promise.all([audible.load(), audio.refresh()]);
		if (token !== this.token) return;
		this.pump();
	}

	private refuse(token: number, item: DownloadItem, e: unknown) {
		if (token !== this.token) return;
		this.running = null;
		this.progress = null;
		const raw = errorMessage(e);
		const noFolder = raw.startsWith(NO_FOLDER);
		const message = noFolder ? (session.isAdmin ? NO_FOLDER_HELP : NO_FOLDER_MEMBER) : raw;
		const run = this.run ?? newRun(1);
		for (const i of this.items) {
			if (i.id === item.id || i.state === "queued") run.failed.push({ title: i.title, message });
		}
		this.items = this.items.map((i): DownloadItem => (i.id === item.id || i.state === "queued" ? { ...i, state: "failed", message } : i));
		this.run = run;
		this.cancelling = false;
		if (noFolder) {
			this.run = null;
			this.noFolder();
		} else this.settle(false);
	}

	private settle(cancelled: boolean) {
		const run = this.run;
		this.run = null;
		this.items = this.items.filter((i) => i.state !== "done");
		if (run) report(run, cancelled, this.target);
	}
}

export const downloads = new DownloadsState();
