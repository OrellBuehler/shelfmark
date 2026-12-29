export const passkeysWork = typeof window !== "undefined" && !!window.PublicKeyCredential;

function decode(text: string) {
	return Uint8Array.from(atob(text.replaceAll("-", "+").replaceAll("_", "/")), (c) => c.charCodeAt(0));
}

function encode(buffer: ArrayBuffer | null) {
	if (!buffer) return null;
	return btoa(String.fromCharCode(...new Uint8Array(buffer)))
		.replaceAll("+", "-")
		.replaceAll("/", "_")
		.replaceAll("=", "");
}

const named = (list?: any[]) => list?.map((c) => ({ ...c, id: decode(c.id) }));

async function ask(prompt: () => Promise<Credential | null>) {
	let made: Credential | null;
	try {
		made = await prompt();
	} catch (e) {
		const name = e instanceof Error ? e.name : "";
		if (name === "NotAllowedError" || name === "AbortError") return null;
		if (name === "InvalidStateError") throw "This device already has a passkey for your account";
		if (name === "SecurityError") throw "Passkeys need the server to have a domain name and HTTPS";
		throw e;
	}
	return made as PublicKeyCredential | null;
}

const base = (made: PublicKeyCredential) => ({ id: made.id, rawId: encode(made.rawId), type: made.type, extensions: {} });

export async function createPasskey(options: any) {
	const publicKey: PublicKeyCredentialCreationOptions = {
		...options,
		challenge: decode(options.challenge),
		user: { ...options.user, id: decode(options.user.id) },
		excludeCredentials: named(options.excludeCredentials)
	};
	const made = await ask(() => navigator.credentials.create({ publicKey }));
	if (!made) return null;
	const response = made.response as AuthenticatorAttestationResponse;
	return {
		...base(made),
		response: { attestationObject: encode(response.attestationObject), clientDataJSON: encode(response.clientDataJSON) }
	};
}

export async function usePasskey(options: any) {
	const publicKey: PublicKeyCredentialRequestOptions = {
		...options,
		challenge: decode(options.challenge),
		allowCredentials: named(options.allowCredentials)
	};
	const made = await ask(() => navigator.credentials.get({ publicKey }));
	if (!made) return null;
	const response = made.response as AuthenticatorAssertionResponse;
	return {
		...base(made),
		response: {
			authenticatorData: encode(response.authenticatorData),
			clientDataJSON: encode(response.clientDataJSON),
			signature: encode(response.signature),
			userHandle: encode(response.userHandle)
		}
	};
}
