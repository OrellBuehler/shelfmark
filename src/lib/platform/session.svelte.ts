class Session {
	ready = $state(false);
	authenticated = $state(false);
	started = $state(false);
	proxy = $state(false);
	renewed = $state(0);
	version = $state("");
	error = $state("");
	generation = 0;
	#waiting: (() => void)[] = [];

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
