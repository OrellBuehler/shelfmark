import { toast } from "svelte-sonner";
import { api, type AudibleStatus, type AudibleSyncResult, type JobEnd, type JobProgress } from "#lib/api";
import { errorMessage, plural } from "#lib/format";
import { platform, type FileRef } from "#lib/platform";
import { audio } from "#lib/stores/audio.svelte";

const SIGN_IN_MAX = 1024 * 1024;

const EMPTY: AudibleStatus = { source: null, detected: null, accounts: [], error: null, lastSync: null, titles: 0, notDownloaded: 0, imported: false };

interface SyncJob {
	progress: JobProgress | null;
	cancelling: boolean;
}

interface SignIn {
	id: string | null;
	url: string;
	phase: "starting" | "window" | "paste" | "finishing";
	blocked: boolean;
}

function report(end: JobEnd<AudibleSyncResult>) {
	if (end.event === "failed") return toast.error(`Audible sync failed: ${end.message}`);
	if (end.event === "cancelled") return toast.info("Audible sync cancelled");
	const r = end.result;
	const shown = r.failed.slice(0, 3).map((f) => `${f.name}: ${f.message}`);
	if (r.failed.length > shown.length) shown.push(`and ${r.failed.length - shown.length} more`);
	const description = shown.join("\n") || undefined;
	if (!r.accounts && r.failed.length) return toast.error("Audible sync failed", { description, duration: 10000 });
	const parts = [plural(r.titles, "title")];
	if (r.added) parts.push(`${r.added.toLocaleString()} new`);
	if (r.removed) parts.push(`${r.removed.toLocaleString()} removed`);
	const text = `Audible: ${parts.join(", ")}`;
	if (r.failed.length) toast.warning(text, { description, duration: 10000 });
	else toast.success(text);
}

class AudibleState {
	status = $state.raw<AudibleStatus>(EMPTY);
	job = $state.raw<SyncJob | null>(null);

	login = $state.raw<SignIn | null>(null);
	loginError = $state<string | null>(null);

	connected = $derived(this.status.source !== null);
	hasTitles = $derived(this.status.titles > 0);

	private running: { cancel: () => void } | null = null;
	private token = 0;
	private attempt = 0;

	reset() {
		this.token++;
		this.running?.cancel();
		this.running = null;
		this.job = null;
		this.status = EMPTY;
		this.dropLogin();
	}

	private dropLogin() {
		this.attempt++;
		const id = this.login?.id;
		this.login = null;
		this.loginError = null;
		if (id) api.audibleLoginCancel(id).catch(() => {});
	}

	async signIn(locale: string) {
		if (this.login) return;
		this.loginError = null;
		this.login = { id: null, url: "", phase: "starting", blocked: false };
		const attempt = this.attempt;
		let start;
		try {
			start = await api.audibleLoginStart(locale);
		} catch (e) {
			if (this.attempt !== attempt) return;
			this.login = null;
			this.loginError = errorMessage(e);
			return;
		}
		if (this.attempt !== attempt) {
			api.audibleLoginCancel(start.id).catch(() => {});
			return;
		}
		if (platform.caps.nativePickers) return this.signInInWindow(start.id, start.url, start.landing);
		const tab = window.open(start.url, "_blank");
		if (tab) tab.opener = null;
		this.login = { id: start.id, url: start.url, phase: "paste", blocked: !tab };
	}

	private async signInInWindow(id: string, url: string, landing: string) {
		this.login = { id, url, phase: "window", blocked: false };
		let redirect: string | null;
		try {
			redirect = await api.audibleSignInWindow(url, landing);
		} catch (e) {
			this.fail(id, e);
			return;
		}
		if (this.login?.id !== id) return;
		if (redirect === null) {
			this.dropLogin();
			return;
		}
		await this.finishSignIn(redirect);
	}

	async finishSignIn(redirect: string) {
		const login = this.login;
		if (!login?.id || login.phase === "finishing") return;
		const { id } = login;
		this.loginError = null;
		this.login = { ...login, phase: "finishing" };
		try {
			const status = await api.audibleLoginFinish(id, redirect.trim());
			if (this.login?.id !== id) return;
			this.status = status;
			this.login = null;
			toast.success("Signed in to Audible", { action: { label: "Sync now", onClick: () => this.sync() } });
		} catch (e) {
			if (this.login?.id !== id) return;
			if (platform.caps.nativePickers) this.fail(id, e);
			else {
				this.login = { ...login, phase: "paste" };
				this.loginError = errorMessage(e);
			}
		}
	}

	private fail(id: string, e: unknown) {
		if (this.login?.id !== id) return;
		this.login = null;
		this.loginError = errorMessage(e);
		api.audibleLoginCancel(id).catch(() => {});
	}

	cancelSignIn() {
		if (this.login?.phase === "window") return;
		this.dropLogin();
	}

	async load() {
		try {
			this.status = await api.audibleStatus();
		} catch (e) {
			toast.error(`Could not load Audible status: ${errorMessage(e)}`);
		}
	}

	async connect(file?: FileRef) {
		if (file instanceof File && file.size > SIGN_IN_MAX) {
			toast.error("Could not connect to Audible", {
				description: `${file.name} is too large to be a sign-in file. Choose Libation's AccountsSettings.json.`
			});
			return;
		}
		try {
			this.status = await api.audibleConnect(file);
		} catch (e) {
			toast.error(`Could not connect to Audible: ${errorMessage(e)}`);
			return;
		}
		this.sync();
	}

	async disconnect() {
		try {
			this.status = await api.audibleDisconnect();
			await audio.refresh();
			toast.success("Disconnected from Audible", {
				description: "Not-downloaded titles were removed from Shelfmark. Your files were not touched."
			});
		} catch (e) {
			toast.error(`Could not disconnect: ${errorMessage(e)}`);
		}
	}

	async removeAccount(key: string, name: string) {
		try {
			this.status = await api.audibleRemoveAccount(key);
			await audio.refresh();
			toast.success(`Removed ${name}`, { description: "Its not-downloaded titles were removed from Shelfmark. Your files were not touched." });
		} catch (e) {
			toast.error(`Could not remove the account: ${errorMessage(e)}`);
		}
	}

	sync() {
		if (this.job) return;
		const token = ++this.token;
		this.job = { progress: null, cancelling: false };
		const job = api.audibleSync((progress) => {
			if (token === this.token && this.job) this.job = { ...this.job, progress };
		});
		this.running = job;
		const finish = async (end: JobEnd<AudibleSyncResult>) => {
			if (token !== this.token) return;
			this.job = null;
			this.running = null;
			await this.load();
			await audio.refresh();
			report(end);
		};
		job.result.then(finish, (e) => finish({ event: "failed", message: errorMessage(e) }));
	}

	cancel() {
		if (!this.job || this.job.cancelling) return;
		this.job = { ...this.job, cancelling: true };
		this.running?.cancel();
	}
}

export const audible = new AudibleState();
