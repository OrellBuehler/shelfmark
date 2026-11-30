class Session {
	ready = $state(false);
	authenticated = $state(false);
	started = $state(false);
	version = $state("");
	error = $state("");
	#waiting: (() => void)[] = [];

	expired() {
		this.authenticated = false;
		return new Promise<void>((resolve) => this.#waiting.push(resolve));
	}

	signedIn() {
		this.authenticated = true;
		this.started = true;
		this.error = "";
		for (const resolve of this.#waiting.splice(0)) resolve();
	}
}

export const session = new Session();
