import { toast } from "svelte-sonner";
import { api, audiobookFileUrl, coverUrl, type Annotation, type AudiobookInfo, type BookSummary } from "#lib/api";
import { baseName } from "#lib/format";
import { addAnnotation, addListening, annotations, heard, newId, send } from "#lib/reader/sync";
import { lib } from "#lib/stores/library.svelte";

export interface Chapter {
	title: string;
	start: number;
	end: number;
}

interface Track {
	url: string;
	start: number;
	duration: number;
}

export const RATES = [0.75, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3];
export const BACK_MS = 15_000;
export const FORWARD_MS = 30_000;
const SAVE_EVERY = 15_000;
const RESTART_WITHIN = 30_000;
const LONGEST_TICK = 5000;
const LONG_PAUSE = 600_000;
const RATE_KEY = "shelfmark.player.rate";

function storedRate() {
	try {
		const r = Number(localStorage.getItem(RATE_KEY));
		return RATES.includes(r) ? r : 1;
	} catch {
		return 1;
	}
}

function chaptersOf(info: AudiobookInfo, tracks: Track[], duration: number): Chapter[] {
	const marks = info.chapters.length
		? info.chapters.map((c) => ({ title: c.title, start: c.startMs }))
		: tracks.length > 1
			? info.files
					.filter((f) => f.kind === "audio")
					.map((f, i) => ({ title: f.title || baseName(f.relPath).replace(/\.[^.]+$/, ""), start: tracks[i].start }))
			: [];
	return marks
		.filter((m) => m.start < duration || !duration)
		.map((m, i, all) => ({ ...m, end: all[i + 1]?.start ?? duration }));
}

const byPosition = (a: Annotation, b: Annotation) => Number(a.position) - Number(b.position);

class Player {
	entry = $state<BookSummary | null>(null);
	audiobookId = $state<number | null>(null);
	title = $state("");
	authors = $state<string[]>([]);
	chapters = $state.raw<Chapter[]>([]);
	bookmarks = $state.raw<Annotation[]>([]);
	duration = $state(0);
	position = $state(0);
	playing = $state(false);
	loading = $state(false);
	rate = $state(typeof window === "undefined" ? 1 : storedRate());
	sleepAt = $state<number | null>(null);
	sleepChapter = $state<number | null>(null);
	now = $state(Date.now());

	chapterIndex = $derived.by(() => {
		const list = this.chapters;
		let lo = 0;
		let hi = list.length - 1;
		let found = -1;
		while (lo <= hi) {
			const mid = (lo + hi) >> 1;
			if (list[mid].start <= this.position + 1) {
				found = mid;
				lo = mid + 1;
			} else hi = mid - 1;
		}
		return found;
	});
	chapter = $derived(this.chapters[this.chapterIndex] ?? null);

	private tracks: Track[] = [];
	private track = -1;
	private audio: HTMLAudioElement | null = null;
	private pendingSeek: number | null = null;
	private savedAt = 0;
	private session = 0;
	private listening = { id: "", start: 0, ms: 0 };
	private tickedAt = 0;
	private clock: ReturnType<typeof setInterval> | null = null;

	private element() {
		if (this.audio) return this.audio;
		const a = new Audio();
		a.preload = "auto";
		a.addEventListener("loadedmetadata", () => {
			if (this.pendingSeek !== null) {
				a.currentTime = this.pendingSeek / 1000;
				this.pendingSeek = null;
			}
		});
		a.addEventListener("timeupdate", () => this.tick());
		a.addEventListener("play", () => {
			const now = Date.now();
			if (!this.listening.id || now - this.tickedAt > LONG_PAUSE) this.listening = { id: newId(), start: now, ms: 0 };
			this.tickedAt = now;
			this.playing = true;
		});
		a.addEventListener("pause", () => {
			this.count();
			this.playing = false;
			this.save(true);
		});
		a.addEventListener("waiting", () => (this.loading = true));
		a.addEventListener("playing", () => (this.loading = false));
		a.addEventListener("canplay", () => (this.loading = false));
		a.addEventListener("ended", () => this.ended());
		a.addEventListener("error", () => {
			if (!a.getAttribute("src")) return;
			this.loading = false;
			this.playing = false;
			toast.error("Could not play this audiobook", {
				description: "The file may have been moved, or its format is not supported here."
			});
		});
		this.setupMediaSession();
		this.audio = a;
		return a;
	}

	async open(entry: BookSummary, startMs?: number) {
		const id = entry.audiobookId;
		if (id === null || entry.audio?.state === "remote") return;
		if (id === this.audiobookId) {
			if (startMs !== undefined) this.seek(startMs);
			return this.play();
		}
		this.save(true);
		const mine = ++this.session;
		this.loading = true;
		let info: AudiobookInfo;
		let resume = 0;
		try {
			const [i, at] = await Promise.all([api.audiobook(id), startMs === undefined ? heard(id).catch(() => 0) : 0]);
			info = i;
			resume = at;
		} catch (e) {
			if (mine === this.session) this.loading = false;
			return lib.fail("Could not open audiobook", e);
		}
		if (mine !== this.session) return;
		const files = info.files.filter((f) => f.kind === "audio");
		if (info.state !== "present" || !files.length) {
			this.loading = false;
			return void toast.error("This audiobook has no audio files to play");
		}
		let start = 0;
		this.tracks = files.map((f, n) => {
			const duration = f.durationMs ?? (files.length === 1 ? info.durationMs : 0);
			const t = { url: audiobookFileUrl(id, n), start, duration };
			start += duration;
			return t;
		});
		this.duration = Math.max(start, info.durationMs);
		this.chapters = chaptersOf(info, this.tracks, this.duration);
		this.entry = entry;
		this.audiobookId = id;
		this.title = info.title;
		this.authors = info.authors;
		this.track = -1;
		this.position = 0;
		this.savedAt = Date.now();
		this.listening = { id: "", start: 0, ms: 0 };
		this.bookmarks = [];
		void annotations(-id).then(
			(all) => {
				if (mine === this.session) this.bookmarks = all.filter((a) => a.kind === "bookmark").sort(byPosition);
			},
			() => {}
		);
		if (startMs === undefined) startMs = this.duration && resume > this.duration - RESTART_WITHIN ? 0 : resume;
		this.updateMetadata();
		this.seek(startMs);
		this.play();
		if (!entry.status || entry.status === "want") void lib.setBookStatus(entry.id, { status: "reading" });
	}

	play() {
		const a = this.audio;
		if (!a || this.audiobookId === null) return;
		a.play().catch((e: unknown) => {
			if (e instanceof DOMException && e.name === "AbortError") return;
			this.loading = false;
			this.playing = false;
		});
	}

	pause() {
		this.audio?.pause();
	}

	toggle() {
		if (this.playing) this.pause();
		else this.play();
	}

	seek(ms: number) {
		if (!this.tracks.length) return;
		const target = Math.max(0, Math.min(ms, Math.max(0, this.duration - 250)));
		let n = 0;
		while (n + 1 < this.tracks.length && this.tracks[n + 1].start <= target) n++;
		const offset = target - this.tracks[n].start;
		const a = this.element();
		this.position = target;
		if (n !== this.track) {
			this.track = n;
			this.pendingSeek = offset;
			this.loading = true;
			a.src = this.tracks[n].url;
			a.defaultPlaybackRate = this.rate;
			a.playbackRate = this.rate;
		} else if (a.readyState >= HTMLMediaElement.HAVE_METADATA) {
			a.currentTime = offset / 1000;
		} else this.pendingSeek = offset;
		this.updatePosition();
	}

	skip(deltaMs: number) {
		this.seek(this.position + deltaMs);
	}

	previousChapter() {
		const i = this.chapterIndex;
		if (i < 0) return this.seek(0);
		const c = this.chapters[i];
		this.seek(this.position - c.start > 3000 || i === 0 ? c.start : this.chapters[i - 1].start);
	}

	nextChapter() {
		const next = this.chapters[this.chapterIndex + 1];
		if (next) this.seek(next.start);
	}

	setRate(rate: number) {
		this.rate = rate;
		if (this.audio) {
			this.audio.defaultPlaybackRate = rate;
			this.audio.playbackRate = rate;
		}
		try {
			localStorage.setItem(RATE_KEY, String(rate));
		} catch {
			// storage unavailable
		}
		this.updatePosition();
	}

	sleepIn(minutes: number | null) {
		this.sleepChapter = null;
		this.sleepAt = minutes === null ? null : Date.now() + minutes * 60_000;
		this.runClock();
	}

	sleepAtChapterEnd() {
		this.sleepAt = null;
		this.sleepChapter = this.chapterIndex >= 0 ? this.chapterIndex : null;
		this.runClock();
	}

	get sleeping() {
		return this.sleepAt !== null || this.sleepChapter !== null;
	}

	bookmark() {
		if (this.audiobookId === null) return;
		const now = new Date().toISOString();
		const mark: Annotation = {
			id: newId(),
			bookId: -this.audiobookId,
			kind: "bookmark",
			position: String(Math.round(this.position) / 1000),
			text: null,
			note: null,
			color: null,
			chapter: this.chapter?.title ?? null,
			created: now,
			updated: now
		};
		addAnnotation(mark);
		this.bookmarks = [...this.bookmarks, mark].sort(byPosition);
	}

	removeBookmark(mark: Annotation) {
		addAnnotation(mark, true);
		this.bookmarks = this.bookmarks.filter((b) => b.id !== mark.id);
	}

	async renew(id: number) {
		if (id !== this.audiobookId) return;
		const info = await api.audiobook(id).catch(() => null);
		if (info && id === this.audiobookId) this.chapters = chaptersOf(info, this.tracks, this.duration);
	}

	close() {
		this.save(true);
		this.session++;
		const a = this.audio;
		if (a) {
			a.pause();
			a.removeAttribute("src");
			a.load();
		}
		this.entry = null;
		this.audiobookId = null;
		this.tracks = [];
		this.chapters = [];
		this.bookmarks = [];
		this.track = -1;
		this.playing = false;
		this.loading = false;
		this.sleepIn(null);
		if ("mediaSession" in navigator) {
			navigator.mediaSession.metadata = null;
			navigator.mediaSession.playbackState = "none";
		}
	}

	save(force = false) {
		const id = this.audiobookId;
		if (id === null || !this.duration || !this.listening.id) return;
		const now = Date.now();
		if (!force && now - this.savedAt < SAVE_EVERY) return;
		this.savedAt = now;
		const position = Math.round(this.position);
		const progress = Math.min(1, position / this.duration);
		const { start, ms } = this.listening;
		addListening({ id: this.listening.id, audiobook: id, start, at: now, seconds: Math.round(ms / 1000), position, fraction: progress });
		lib.setProgress(-id, progress);
	}

	private count() {
		const now = Date.now();
		if (this.playing && !this.loading) this.listening.ms += Math.min(LONGEST_TICK, now - this.tickedAt);
		this.tickedAt = now;
	}

	private tick() {
		const a = this.audio;
		if (!a || this.track < 0 || this.pendingSeek !== null) return;
		this.count();
		this.position = this.tracks[this.track].start + a.currentTime * 1000;
		if (this.sleepChapter !== null) {
			const c = this.chapters[this.sleepChapter];
			if (!c || this.position >= c.end - 300) {
				this.sleepChapter = null;
				this.pause();
			}
		}
		if (this.playing) this.save();
	}

	private ended() {
		if (this.track + 1 < this.tracks.length) {
			this.seek(this.tracks[this.track + 1].start);
			this.play();
			return;
		}
		this.position = this.duration;
		this.playing = false;
		this.sleepIn(null);
		this.save(true);
		if (this.entry) void lib.setBookStatus(this.entry.id, { status: "read" });
	}

	private runClock() {
		if (this.clock) clearInterval(this.clock);
		this.clock = null;
		if (this.sleepAt === null) return;
		this.now = Date.now();
		this.clock = setInterval(() => {
			this.now = Date.now();
			if (this.sleepAt !== null && this.now >= this.sleepAt) {
				this.pause();
				this.sleepIn(null);
			}
		}, 1000);
	}

	private setupMediaSession() {
		if (!("mediaSession" in navigator)) return;
		const ms = navigator.mediaSession;
		const handlers: [MediaSessionAction, MediaSessionActionHandler][] = [
			["play", () => this.play()],
			["pause", () => this.pause()],
			["seekbackward", (d) => this.skip(-(d.seekOffset ? d.seekOffset * 1000 : BACK_MS))],
			["seekforward", (d) => this.skip(d.seekOffset ? d.seekOffset * 1000 : FORWARD_MS)],
			["previoustrack", () => this.previousChapter()],
			["nexttrack", () => this.nextChapter()],
			["seekto", (d) => d.seekTime !== undefined && this.seek(d.seekTime * 1000)]
		];
		for (const [action, handler] of handlers) {
			try {
				ms.setActionHandler(action, handler);
			} catch {
				// unsupported action
			}
		}
	}

	private updateMetadata() {
		if (!("mediaSession" in navigator) || !this.entry) return;
		const artwork = this.entry.hasCover || this.entry.audio?.hasCover ? [{ src: new URL(coverUrl(this.entry, 512), location.href).href }] : [];
		navigator.mediaSession.metadata = new MediaMetadata({
			title: this.title,
			artist: this.authors.join(", "),
			artwork
		});
	}

	private updatePosition() {
		if (!("mediaSession" in navigator) || !this.duration) return;
		try {
			navigator.mediaSession.setPositionState({
				duration: this.duration / 1000,
				position: Math.min(this.position, this.duration) / 1000,
				playbackRate: this.rate
			});
		} catch {
			// invalid state
		}
	}
}

export const player = new Player();

if (typeof window !== "undefined") {
	window.addEventListener("pagehide", () => {
		if (player.audiobookId === null) return;
		player.save(true);
		void send(true);
	});
	$effect.root(() => {
		$effect(() => {
			if ("mediaSession" in navigator) navigator.mediaSession.playbackState = player.playing ? "playing" : player.audiobookId === null ? "none" : "paused";
		});
	});
}
