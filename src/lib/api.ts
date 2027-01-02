import { platform, type FileRef } from "./platform";
import { session } from "./platform/session.svelte";

const desktopOnly = new Set(["show_in_folder", "open_externally", "audio_issue_reveal", "audio_show_in_folder", "audio_open", "audible_sign_in_window"]);

function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
	return desktopOnly.has(cmd) ? platform.command<T>(cmd, args) : platform.invoke<T>(cmd, args);
}

export type BookId = number;
export type AudiobookId = number;

export type Scope = "all" | "ebooks" | "audiobooks";
export type EntryKind = "ebook" | "audiobook" | "both";
export type AudioState = "present" | "missing" | "remote";
export type AudioLayout = "libation" | "author-title";

export interface AudioBrief {
	narrators: string[];
	durationMs: number;
	format: string;
	fileCount: number;
	size: number;
	asin: string | null;
	state: AudioState;
	accounts: string[];
	count: number;
	hasCover: boolean;
}

export interface Metadata {
	title: string | null;
	titleSort: string | null;
	authors: string[];
	authorSort: string | null;
	series: string | null;
	seriesIndex: number | null;
	tags: string[];
	publisher: string | null;
	pubdate: string | null;
	languages: string[];
	identifiers: Record<string, string>;
	rating: number | null;
	comments: string | null;
	uuid: string | null;
}

export type ReadStatus = "want" | "reading" | "read";

export interface BookStatus {
	status: ReadStatus | null;
	rating: number | null;
}

export interface BookSummary {
	id: BookId;
	title: string;
	sort: string;
	authors: string[];
	authorSort: string;
	series: string | null;
	seriesIndex: number;
	tags: string[];
	publisher: string | null;
	languages: string[];
	rating: number | null;
	formats: string[];
	identifiers: Record<string, string>;
	hasCover: boolean;
	size: number;
	timestamp: string;
	pubdate: string | null;
	lastModified: string;
	kind: EntryKind;
	audiobookId: AudiobookId | null;
	audio: AudioBrief | null;
	pairedBookId: BookId | null;
	status?: ReadStatus | null;
	myRating?: number | null;
}

export interface FormatFile {
	format: string;
	fileName: string;
	size: number;
}

export interface Book extends BookSummary {
	comments: string | null;
	uuid: string;
	path: string;
	files: FormatFile[];
}

export type SortField =
	| "title"
	| "author"
	| "series"
	| "added"
	| "published"
	| "modified"
	| "rating"
	| "size"
	| "publisher"
	| "duration";

export interface ListQuery {
	search?: string | null;
	sortBy?: SortField;
	descending?: boolean;
	scope?: Scope;
}

export interface BookPatch {
	title?: string;
	titleSort?: string;
	authors?: string[];
	authorSort?: string;
	series?: string;
	seriesIndex?: number;
	tags?: string[];
	publisher?: string;
	pubdate?: string;
	languages?: string[];
	identifiers?: Record<string, string>;
	rating?: number;
	comments?: string;
}

export interface BulkPatch {
	authors?: string[];
	series?: string;
	seriesStart?: number;
	addTags?: string[];
	removeTags?: string[];
	clearTags?: boolean;
	publisher?: string;
	pubdate?: string;
	languages?: string[];
	rating?: number;
}

export interface CategoryItem {
	id: number | null;
	name: string;
	count: number;
	search: string;
}

export interface Category {
	key: string;
	items: CategoryItem[];
}

export interface SavedSearch {
	name: string;
	query: string;
}

export interface LibraryInfo {
	path: string;
	name: string;
	bookCount: number;
}

export interface AddOutcome {
	path: string;
	bookId: BookId | null;
	error: string | null;
}

export interface IdentifyQuery {
	title?: string | null;
	authors?: string[];
	isbn?: string | null;
}

export interface SourceResult {
	source: string;
	metadata: Metadata;
	coverUrl: string | null;
	url: string | null;
}

export type DiscoverMark = "want" | "hidden";

export interface DiscoverLink {
	label: string;
	url: string;
}

export interface DiscoverItem {
	key: string;
	kind: EntryKind;
	title: string;
	authors: string[];
	narrators: string[];
	series: string | null;
	seriesIndex: number | null;
	year: number | null;
	description: string | null;
	coverUrl: string | null;
	rating: number | null;
	ratingCount: number | null;
	subjects: string[];
	language: string | null;
	isbn: string | null;
	asin: string | null;
	url: string | null;
	links: DiscoverLink[];
	gutenbergId: number | null;
	owned: BookId | null;
	mark: DiscoverMark | null;
}

export interface ShelfInfo {
	id: string;
	group: string;
	title: string;
	reason: string | null;
}

export interface DiscoverCountry {
	code: string;
	name: string;
}

export type DeviceKind = "kobo" | "kindle" | "pocketBook" | "tolino" | "generic" | "folder";

export interface Device {
	id: string;
	name: string;
	kind: DeviceKind;
	root: string;
	booksDir: string;
	totalBytes: number;
	freeBytes: number;
	supportedFormats: string[];
	info: DeviceInfo[];
}

export interface DeviceInfo {
	label: string;
	value: string;
}

export interface DeviceBook {
	path: string;
	relPath: string;
	title: string;
	authors: string[];
	format: string;
	size: number;
	modified: string | null;
	uuid: string | null;
}

export interface SendOutcome {
	bookId: BookId;
	book: DeviceBook | null;
	converted: boolean;
	error: string | null;
}

export interface ReadingState {
	bookId: BookId;
	format: string;
	position: string | null;
	progress: number;
	updated: string;
}

export interface RecentReading {
	id: BookId;
	progress: number;
	updated: string;
}

export type AnnotationKind = "highlight" | "bookmark";

export interface Annotation {
	id: string;
	bookId: BookId;
	kind: AnnotationKind;
	position: string;
	text: string | null;
	note: string | null;
	color: string | null;
	chapter: string | null;
	created: string;
	updated: string;
}

export interface MarkedBook {
	book: BookSummary;
	marks: Annotation[];
}

export interface Highlights {
	today: string | null;
	books: MarkedBook[];
}

export interface ReadAt {
	book: BookId;
	source: string;
	device: string | null;
	format: string | null;
	at: number;
	fraction: number;
	cfi: string | null;
	page: number | null;
}

export interface SyncPosition {
	book: BookId;
	format: string;
	at: number;
	fraction: number;
	cfi: string;
}

export interface SyncSpan {
	id: string;
	book: BookId;
	start: number;
	seconds: number;
	from: number;
	to: number;
	pages: number | null;
}

export interface SyncAnnotation {
	id: string;
	book: BookId;
	kind: AnnotationKind;
	cfi: string | null;
	position: number | null;
	text: string | null;
	note: string | null;
	color: string | null;
	chapter: string | null;
	created: string;
	updated: number;
	deleted: boolean;
}

export interface SyncStatus {
	book: BookId;
	status: ReadStatus | null;
	rating: number | null;
	at: number;
}

export interface SyncListening {
	id: string;
	audiobook: number;
	start: number;
	at: number;
	seconds: number;
	position: number;
	fraction: number;
}

export interface SyncQueue {
	positions: SyncPosition[];
	spans: SyncSpan[];
	annotations: SyncAnnotation[];
	statuses: SyncStatus[];
	listened: SyncListening[];
}

export interface SyncRequest extends SyncQueue {
	device: { id: string; name: string };
	sentAt: number;
	pull: boolean;
}

export interface BookPassage {
	chapter: string | null;
	before: string;
	text: string;
	after: string;
	locator: {
		href: string;
		type: string;
		locations: { progression: number; totalProgression: number };
		text: { before: string; highlight: string };
	};
}

export interface InsideBook {
	book: BookSummary;
	format: string;
	passages: BookPassage[];
}

export interface InsideBooks {
	books: InsideBook[];
	closest: boolean;
	more: boolean;
	left: number;
	unread: number;
}

export interface AudioRoot {
	id: number;
	path: string;
	inLibrary: boolean;
	managed: boolean;
	layout: AudioLayout;
	label: string | null;
	enabled: boolean;
	lastScan: string | null;
	lastScanOk: boolean | null;
	audiobooks: number;
	missing: number;
	available?: boolean;
	rename?: boolean;
}

export interface AudioIssue {
	rootId: number;
	path: string;
	message: string;
	kind: "duplicate" | "error";
	set: string | null;
}

export interface AudioCopy {
	path: string;
	fullPath: string;
	inLibrary: boolean;
	size: number;
	modified: string;
	format: string;
	durationMs: number | null;
	bitrate: number | null;
	title: string | null;
	album: string | null;
	subtitle: string | null;
	authors: string[];
	narrators: string[];
	series: string | null;
	seriesIndex: number | null;
	publisher: string | null;
	language: string | null;
	genres: string[];
	releaseDate: string | null;
	asin: string | null;
	hasCover: boolean;
	error: string | null;
}

export interface AudioStatus {
	roots: AudioRoot[];
	audiobooks: number;
	issues: AudioIssue[];
}

export interface RootPatch {
	path?: string;
	managed?: boolean;
	layout?: AudioLayout;
	label?: string;
	enabled?: boolean;
	rename?: boolean;
}

export interface ScanSummary {
	audiobooks: number;
	added: number;
	updated: number;
	unchanged: number;
	missing: number;
	issues: number;
	complete: boolean;
	renamed?: number;
}

export type NameKind = "ebooks" | "audiobooks";

export type Naming = Record<NameKind, string | null>;

export interface NamedFile {
	title: string;
	from: string;
	to: string;
}

export interface NamePreview {
	problem: string | null;
	samples: NamedFile[];
}

export interface RenameSummary {
	total: number;
	renamed: number;
	files: NamedFile[];
	skipped: number;
	problems: { title: string; path: string; message: string }[];
	cancelled: boolean;
}

export interface TransferTarget {
	destRootId?: number;
	destFolder?: string;
}

export interface TransferOptions extends TransferTarget {
	mode: "copy" | "move";
	verify: "quick" | "full";
}

export interface TransferPlanItem {
	audiobookId: AudiobookId;
	title: string;
	destDir: string;
	key: string;
	files: { src: string; dest: string; size: number }[];
	bytes: number;
	skip: string | null;
}

export interface TransferPlan {
	items: TransferPlanItem[];
	totalBytes: number;
	freeBytes: number | null;
	enoughSpace: boolean;
	destPath: string;
}

export interface TransferNote {
	audiobookId: AudiobookId;
	title: string;
	message: string;
}

export interface TransferResult {
	done: number;
	skipped: TransferNote[];
	failed: TransferNote[];
	bytes: number;
	cancelled: boolean;
}

export interface AudibleAccount {
	key: string;
	name: string;
	email: string | null;
	label: string;
	locale: string;
	problem: string | null;
}

export interface AudibleStatus {
	source: string | null;
	detected: string | null;
	accounts: AudibleAccount[];
	error: string | null;
	lastSync: string | null;
	titles: number;
	notDownloaded: number;
	imported: boolean;
}

export interface AudibleLogin {
	id: string;
	url: string;
	landing: string;
}

export interface AudibleSyncResult {
	accounts: number;
	titles: number;
	added: number;
	removed: number;
	failed: { name: string; message: string }[];
}

export interface AudibleDownloadFailure {
	audiobookId: AudiobookId;
	title: string;
	message: string;
}

export interface AudibleDownloadResult {
	done: number;
	failed: AudibleDownloadFailure[];
	cancelled: boolean;
	throttled: boolean;
}

export interface ConverterStatus {
	supported: boolean;
	downloadSize: number;
}

export interface InlineStyle {
	bold?: boolean;
	italic?: boolean;
	code?: boolean;
	color?: number;
	script?: "raised" | "lowered";
}

export type Inline = { text: [string, InlineStyle] } | { page: number } | "break";

export interface ReviewFigure {
	picture: number;
	width: number;
	alt: string;
	caption: Inline[];
}

export type BlockShape =
	| "paragraph"
	| "bullet"
	| "code"
	| { page: number }
	| { heading: number }
	| { numbered: number }
	| { table: { rows: Inline[][][]; header: boolean } }
	| { pictures: ReviewFigure[] };

export type PageRect = [x0: number, y0: number, x1: number, y1: number];

export interface ReviewBlock {
	shape: BlockShape;
	text: Inline[];
	large: boolean;
	boxed: boolean;
	id: string | null;
	origins: { page: number; rect: PageRect }[];
}

export interface ReviewSpot {
	page: number;
	rect: PageRect;
	text: string;
	done: boolean;
}

export interface ConversionReview {
	version: string;
	pages: number;
	colors: [number, number, number][];
	blocks: ReviewBlock[];
	spots: ReviewSpot[];
}

export interface ReviewChanges {
	version: string;
	blocks: (number | ReviewBlock)[];
	done: number[];
	read: Record<number, string>;
}

export interface VisionServer {
	url: string;
	model: string;
	hasKey: boolean;
}

export interface VisionStatus {
	claude: boolean;
	server: VisionServer | null;
}

export interface ReviewSheet {
	page: number;
	blocks: { block: number; type: string; text: string }[];
	spots: { spot: number; rect: PageRect; text: string }[];
}

export interface ReviewAnswer {
	changes: { spot: number | null; block: number; old: string; new: string }[];
	added: { spot: number | null; after: number; type: string; text: string }[];
	cost: number;
}

export interface DownloadChoice {
	rootId: number;
	label: string;
	path: string;
	available: boolean;
}

export interface DownloadTarget {
	rootId: number | null;
	path: string | null;
	choices: DownloadChoice[];
}

export type DownloadPhase = "license" | "downloading" | "decrypting" | "finishing";

export type ImportPhase = "waiting" | "converting" | "listening";

export interface ImportStatus {
	available: boolean;
	downloadSize: number;
	folder: string | null;
}

export interface ImportedAudiobook {
	audiobookId: AudiobookId;
	title: string;
	chapters: number;
	unsure: number;
	source: "file" | "ebook" | "speech" | "tracks" | "nothing";
	problem: string | null;
}

export type JobEvent<R = ScanSummary> =
	| {
			event: "progress";
			phase: "walking" | "reading" | "copying" | "library" | "covers" | "done" | "checking" | "renaming" | DownloadPhase | ImportPhase;
			done: number;
			total: number;
			current: string | null;
			item?: number;
			items?: number;
	  }
	| { event: "done"; result: R }
	| { event: "failed"; message: string }
	| { event: "cancelled" };

export type JobProgress = Extract<JobEvent, { event: "progress" }>;
export type JobEnd<R = ScanSummary> = Exclude<JobEvent<R>, { event: "progress" }>;

export interface AudiobookFile {
	relPath: string;
	kind: "audio" | "cover" | "pdf" | "cue" | "meta";
	size: number;
	durationMs: number | null;
	track: number | null;
	title: string | null;
}

export interface AudiobookChapter {
	title: string;
	startMs: number;
	unsure?: boolean;
}

export interface AudiobookInfo {
	id: AudiobookId;
	rootId: number | null;
	state: AudioState;
	title: string;
	subtitle: string | null;
	authors: string[];
	narrators: string[];
	series: string | null;
	seriesIndex: number | null;
	publisher: string | null;
	language: string | null;
	genres: string[];
	description: string | null;
	asin: string | null;
	isbn: string | null;
	releaseDate: string | null;
	durationMs: number;
	size: number;
	format: string;
	fileCount: number;
	hasCover: boolean;
	added: string;
	modified: string;
	accounts: string[];
	dir: string | null;
	files: AudiobookFile[];
	chapters: AudiobookChapter[];
	location: string | null;
	link: { book: BookSummary; manual: boolean } | null;
	candidates: { book: BookSummary; score: number }[];
}

export interface DirListing {
	path: string;
	parent: string | null;
	dirs: { name: string; path: string }[];
}

export function isAudioEntry(b: Pick<BookSummary, "kind" | "pairedBookId">) {
	return b.kind === "audiobook" || b.pairedBookId !== null;
}

export function runJob<R = ScanSummary>(cmd: string, args: Record<string, unknown>, onProgress: (p: JobProgress) => void) {
	let id: number | null = null;
	let cancelled = false;
	const result = new Promise<JobEnd<R>>((resolve, reject) => {
		const onEvent = (e: JobEvent<R>) => {
			if (e.event === "progress") onProgress(e);
			else resolve(e);
		};
		platform.startJob(cmd, args, onEvent).then((started) => {
			id = started;
			if (cancelled) void invoke("job_cancel", { id });
		}, reject);
	});
	return {
		result,
		cancel() {
			if (cancelled) return;
			cancelled = true;
			if (id !== null) void invoke("job_cancel", { id });
		}
	};
}

export const api = {
	currentLibrary: () => invoke<LibraryInfo | null>("current_library"),
	recentLibraries: () => invoke<LibraryInfo[]>("recent_libraries"),
	openLibrary: (path: string) => invoke<LibraryInfo>("open_library", { path }),
	createLibrary: (path: string) => invoke<LibraryInfo>("create_library", { path }),

	listBooks: (query: ListQuery = {}) => invoke<BookSummary[]>("list_books", { query }),
	searchInside: (query: string, limit?: number) => invoke<InsideBooks>("search_inside", { query, limit: limit ?? null }),
	passageCfi: (book: BookId, format: string, locator: BookPassage["locator"]) =>
		invoke<string | null>("passage_cfi", { book, format, locator }),
	getBook: (id: BookId) => invoke<Book>("get_book", { id }),
	categories: (search?: string | null, scope?: Scope) =>
		invoke<Category[]>("get_categories", { search: search ?? null, scope: scope ?? null }),
	completions: (field: "authors" | "series" | "tags" | "publisher" | "languages") =>
		invoke<string[]>("completions", { field }),
	savedSearches: () => invoke<SavedSearch[]>("saved_searches"),
	setSavedSearches: (searches: SavedSearch[]) => invoke<void>("set_saved_searches", { searches }),

	updateBook: (id: BookId, patch: BookPatch) => invoke<Book>("update_book", { id, patch }),
	bulkUpdate: (ids: BookId[], patch: BulkPatch) => invoke<void>("bulk_update", { ids, patch }),
	setCoverFromFile: async (id: BookId, file: FileRef) => {
		const [path] = await platform.stage([file]);
		return invoke<void>("set_cover_from_file", { id, path });
	},
	setCoverFromUrl: (id: BookId, url: string) => invoke<void>("set_cover_from_url", { id, url }),
	removeCover: (id: BookId) => invoke<void>("remove_cover", { id }),
	embedMetadata: (ids: BookId[]) => invoke<number>("embed_metadata", { ids }),

	addBooks: async (files: FileRef[], onUpload?: (sent: number, total: number) => void) =>
		invoke<AddOutcome[]>("add_books", { paths: await platform.stage(files, onUpload) }),
	addFormat: async (id: BookId, file: FileRef, onUpload?: (sent: number, total: number) => void) => {
		const [path] = await platform.stage([file], onUpload);
		return invoke<Book>("add_format", { id, path });
	},
	removeFormat: (id: BookId, format: string) => invoke<Book>("remove_format", { id, format }),
	converterStatus: () => invoke<ConverterStatus>("converter_status"),
	pdfToEpub: (id: BookId, replace: boolean, onProgress: (p: JobProgress) => void) =>
		runJob<{ bookId: BookId }>("pdf_to_epub", { id, replace }, onProgress),
	reviewSpots: (id: BookId) => invoke<number | null>("review_spots", { id }),
	review: (id: BookId) => invoke<ConversionReview>("review", { id }),
	visionStatus: () => invoke<VisionStatus>("vision_status"),
	setClaudeKey: (key: string | null) => invoke<void>("claude_set_key", { key }),
	visionModels: (url: string, key: string | null) => invoke<string[]>("vision_models", { url, key }),
	connectVision: (server: { url: string; model: string; key: string | null }) => runJob<null>("vision_connect", { server }, () => {}),
	removeVision: () => invoke<void>("vision_remove"),
	readAgain: (reader: keyof VisionStatus, id: BookId, sheet: ReviewSheet) => runJob<ReviewAnswer>("read_again", { reader, id, sheet }, () => {}),
	saveReview: (id: BookId, changes: ReviewChanges) => invoke<Book>("save_review", { id, changes }),
	deleteBooks: (ids: BookId[]) => invoke<void>("delete_books", { ids }),
	showInFolder: (id: BookId) => invoke<void>("show_in_folder", { id }),
	openExternally: (id: BookId, format: string) => invoke<void>("open_externally", { id, format }),

	identify: (query: IdentifyQuery) => invoke<SourceResult[]>("identify", { query }),
	bestMetadata: (id: BookId) => invoke<SourceResult | null>("best_metadata", { id }),

	discoverCountries: () => invoke<DiscoverCountry[]>("discover_countries"),
	discoverShelves: (scope: Scope, country: string) => invoke<ShelfInfo[]>("discover_shelves", { scope, country }),
	discoverShelf: (id: string, scope: Scope, country: string) => invoke<DiscoverItem[]>("discover_shelf", { id, scope, country }),
	discoverSearch: (text: string, scope: Scope, country: string) => invoke<DiscoverItem[]>("discover_search", { text, scope, country }),
	discoverAdd: (gutenbergId: number) => invoke<number>("discover_add", { gutenbergId }),
	discoverDescription: (key: string) => invoke<string | null>("discover_description", { key }),
	wishlist: (country: string) => invoke<DiscoverItem[]>("wishlist", { country }),
	wishlistSet: (item: DiscoverItem, mark: DiscoverMark | null) => invoke<void>("wishlist_set", { item, mark }),

	detectDevices: () => invoke<Device[]>("detect_devices"),
	addFolderDevice: (path: string) => invoke<Device>("add_folder_device", { path }),
	deviceBooks: (deviceId: string) => invoke<DeviceBook[]>("device_books", { deviceId }),
	sendToDevice: (deviceId: string, ids: BookId[]) =>
		invoke<SendOutcome[]>("send_to_device", { deviceId, ids }),
	importFromDevice: (deviceId: string, paths: string[]) =>
		invoke<AddOutcome[]>("import_from_device", { deviceId, paths }),
	deleteDeviceBook: (deviceId: string, path: string) =>
		invoke<void>("delete_device_book", { deviceId, path }),

	bookStatus: (id: BookId) => invoke<BookStatus>("book_status", { id }),
	setBookStatus: (id: BookId, status: ReadStatus | null, rating: number | null) =>
		invoke<BookStatus>("set_book_status", { id, status: status ?? null, rating: rating ?? null }),

	readingProgress: () => invoke<Record<string, number>>("reading_progress"),
	readingRecent: () => invoke<RecentReading[]>("reading_recent"),
	readingState: (id: BookId) => invoke<ReadingState | null>("reading_state", { id }),
	setReadingState: (state: ReadingState) => invoke<void>("set_reading_state", { state }),
	readingPosition: (id: BookId) => invoke<ReadAt[]>("reading_position", { id }),
	sync: (request: SyncRequest, keepalive = false) =>
		platform.invoke<void>("sync", { ...request }, { keepalive }),
	annotations: (id: BookId) => invoke<Annotation[]>("annotations", { id }),
	highlights: () => invoke<Highlights>("highlights", { offset: -new Date().getTimezoneOffset() }),

	audioStatus: () => invoke<AudioStatus>("audio_status"),
	audioAddRoot: (inLibrary: boolean, path?: string) =>
		invoke<AudioRoot>("audio_add_root", { path: path ?? null, inLibrary }),
	audioUpdateRoot: (id: number, patch: RootPatch) => invoke<AudioRoot>("audio_update_root", { id, patch }),
	audioLocateRoot: (id: number, path: string) => invoke<void>("audio_locate_root", { id, path }),
	audioRemoveRoot: (id: number) => invoke<void>("audio_remove_root", { id }),
	audioForgetMissing: (id: number) => invoke<number>("audio_forget_missing", { id }),
	audioScan: (rootIds: number[] | null, onProgress: (p: JobProgress) => void) =>
		runJob("audio_scan", { rootIds }, onProgress),
	naming: () => invoke<Naming>("naming"),
	namingPreview: (kind: NameKind, template: string | null) => invoke<NamePreview>("naming_preview", { kind, template }),
	setNaming: (kind: NameKind, template: string | null) => invoke<Naming>("naming_set", { kind, template }),
	renameFiles: (kind: NameKind, check: boolean, onProgress: (p: JobProgress) => void) =>
		runJob<RenameSummary>("rename_files", { kind, check }, onProgress),
	audioIssueCopies: (rootId: number, path: string) => invoke<AudioCopy[]>("audio_issue_copies", { rootId, path }),
	audioIssuePick: (rootId: number, path: string) => invoke<void>("audio_issue_pick", { rootId, path }),
	audioIssueIgnore: (rootId: number, paths: string[]) => invoke<void>("audio_issue_ignore", { rootId, paths }),
	audioIssueDelete: (rootId: number, path: string) => invoke<void>("audio_issue_delete", { rootId, path }),
	audioIssueReveal: (rootId: number, path: string) => invoke<void>("audio_issue_reveal", { rootId, path }),
	audiobook: (id: AudiobookId) => invoke<AudiobookInfo>("audiobook", { id }),
	audioLink: (audiobookId: AudiobookId, bookId: BookId) => invoke<void>("audio_link", { audiobookId, bookId }),
	audioUnlink: (audiobookId: AudiobookId, bookId: BookId) => invoke<void>("audio_unlink", { audiobookId, bookId }),
	audioResetLink: (audiobookId: AudiobookId) => invoke<void>("audio_reset_link", { audiobookId }),
	audioTransferPlan: (ids: AudiobookId[], target: TransferTarget) =>
		invoke<TransferPlan>("audio_transfer_plan", {
			ids,
			destRootId: target.destRootId ?? null,
			destFolder: target.destFolder ?? null
		}),
	audioImportStatus: () => invoke<ImportStatus>("audio_import_status"),
	audioImport: async (
		files: File[],
		details: { title: string | null; authors: string[]; bookId: BookId | null },
		onUpload: (sent: number, total: number) => void,
		onProgress: (p: JobProgress) => void,
		signal: AbortSignal
	) => {
		const paths = await platform.stage(files, onUpload, signal);
		return runJob<ImportedAudiobook>("audio_import", { paths, ...details }, onProgress);
	},
	audioConvert: (id: AudiobookId, deleteOriginals: boolean, onProgress: (p: JobProgress) => void) =>
		runJob<ImportedAudiobook>("audio_convert", { id, deleteOriginals }, onProgress),
	audioFindChapters: (id: AudiobookId, onProgress: (p: JobProgress) => void) =>
		runJob<ImportedAudiobook>("audio_find_chapters", { id }, onProgress),
	audioSetChapters: (id: AudiobookId, chapters: AudiobookChapter[]) => invoke<void>("audio_set_chapters", { id, chapters }),
	audioTransfer: (ids: AudiobookId[], options: TransferOptions, onProgress: (p: JobProgress) => void) =>
		runJob<TransferResult>(
			"audio_transfer",
			{
				ids,
				destRootId: options.destRootId ?? null,
				destFolder: options.destFolder ?? null,
				mode: options.mode,
				verify: options.verify
			},
			onProgress
		),
	audibleStatus: () => invoke<AudibleStatus>("audible_status"),
	audibleConnect: async (file?: FileRef) => {
		const path = file === undefined ? null : (await platform.stage([file]))[0];
		return invoke<AudibleStatus>("audible_connect", { path });
	},
	audibleLoginStart: (locale: string) => invoke<AudibleLogin>("audible_login_start", { locale }),
	audibleLoginFinish: (id: string, redirect: string) => invoke<AudibleStatus>("audible_login_finish", { id, redirect }),
	audibleLoginCancel: (id: string) => invoke<null>("audible_login_cancel", { id }),
	audibleSignInWindow: (url: string, landing: string) => invoke<string | null>("audible_sign_in_window", { url, landing }),
	audibleDisconnect: () => invoke<AudibleStatus>("audible_disconnect"),
	audibleRemoveAccount: (key: string) => invoke<AudibleStatus>("audible_remove_account", { key }),
	audibleSync: (onProgress: (p: JobProgress) => void) => runJob<AudibleSyncResult>("audible_sync", {}, onProgress),
	audibleDownload: (ids: AudiobookId[], onProgress: (p: JobProgress) => void) =>
		runJob<AudibleDownloadResult>("audible_download", { ids }, onProgress),
	audibleDownloadTarget: () => invoke<DownloadTarget>("audible_download_target"),
	audibleSetDownloadTarget: (rootId: number) => invoke<DownloadTarget>("audible_set_download_target", { rootId }),
	audioShowInFolder: (id: AudiobookId) => invoke<void>("audio_show_in_folder", { id }),
	audioOpen: (id: AudiobookId) => invoke<void>("audio_open", { id }),
	browseDirs: (path?: string) => invoke<DirListing>("browse_dirs", { path })
};

export type CoverRef = Pick<BookSummary, "id" | "lastModified" | "hasCover" | "kind" | "audiobookId" | "pairedBookId" | "audio">;

export function showsAudioCover(book: CoverRef) {
	if (book.audiobookId === null) return false;
	return isAudioEntry(book) ? book.hasCover : !book.hasCover && !!book.audio?.hasCover;
}

export function entryHasCover(book: CoverRef) {
	return book.hasCover || showsAudioCover(book);
}

export function coverUrl(book: CoverRef, width = 400) {
	const path = showsAudioCover(book) ? `a/${book.audiobookId}` : String(book.id);
	const renewed = session.renewed ? `&s=${session.renewed}` : "";
	return `${platform.coverUrl(path)}?w=${width}&v=${encodeURIComponent(book.lastModified)}${renewed}`;
}

export function bookFileUrl(id: BookId, format: string, download = false) {
	return platform.bookUrl(id, format, download);
}

export function reviewImageUrl(id: BookId, kind: "page" | "picture", index: number, version: string) {
	return platform.reviewUrl(id, kind, index, version);
}

export function audiobookFileUrl(id: AudiobookId, index: number) {
	return platform.audioUrl(id, index);
}
