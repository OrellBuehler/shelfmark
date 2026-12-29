export type Role = "admin" | "member";

export interface SessionUser {
	id: number;
	name: string;
	role: Role;
}

export interface SessionInfo {
	authenticated: boolean;
	auth?: string;
	version?: string;
	setup?: boolean;
	user?: SessionUser | null;
}

export class CodeNeeded extends Error {}

class Session {
	ready = $state(false);
	authenticated = $state(false);
	started = $state(false);
	hosted = $state(false);
	auth = $state<"accounts" | "proxy">("accounts");
	user = $state<SessionUser | null>(null);
	setup = $state(false);
	renewed = $state(0);
	version = $state("");
	error = $state("");
	generation = 0;
	#waiting: (() => void)[] = [];

	proxy = $derived(this.auth === "proxy");
	isAdmin = $derived(!this.hosted || this.user?.role === "admin");

	apply(info: SessionInfo) {
		this.version = info.version ?? "";
		this.auth = info.auth === "proxy" ? "proxy" : "accounts";
		this.setup = info.setup === true;
		this.user = info.user ?? null;
	}

	expired(seen: number) {
		if (seen !== this.generation) return Promise.resolve();
		this.authenticated = false;
		return new Promise<void>((resolve) => this.#waiting.push(resolve));
	}

	signedIn() {
		this.generation++;
		if (this.started) this.renewed++;
		this.authenticated = true;
		this.started = true;
		this.error = "";
		for (const resolve of this.#waiting.splice(0)) resolve();
	}
}

export const session = new Session();
