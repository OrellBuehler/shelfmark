import { createPasskey } from "./passkeys";
import { http } from "./platform/web";
import type { Role } from "./platform/session.svelte";

export const MIN_PASSWORD = 12;

export const tooShort = (password: string) => [...password].length < MIN_PASSWORD;

export interface AccountSession {
	id: string;
	created: number;
	lastSeen: number;
	agent: string;
	current: boolean;
}

export interface AccountUser {
	id: number;
	name: string;
	role: Role;
	disabled: boolean;
	created: number;
	hasPassword: boolean;
	twoFactor: boolean;
	passkeys: number;
}

export interface Passkey {
	id: number;
	name: string;
	site: string;
	created: number;
	lastUsed: number | null;
}

export interface SignInMethods {
	twoFactor: boolean;
	recoveryCodes: number;
	passkeys: Passkey[];
}

export interface AuthenticatorSetup {
	secret: string;
	uri: string;
}

export interface UserPatch {
	role?: Role;
	disabled?: boolean;
	password?: string;
}

export const accounts = {
	changePassword: (current: string, password: string) => http<null>("POST", "/api/account/password", { current, password }),
	sessions: () => http<AccountSession[]>("GET", "/api/account/sessions"),
	revokeSession: (id: string) => http<null>("DELETE", `/api/account/sessions/${encodeURIComponent(id)}`),

	signInMethods: () => http<SignInMethods>("GET", "/api/account/sign-in-methods"),
	startTwoFactor: (password: string) => http<AuthenticatorSetup>("POST", "/api/account/two-factor", { password }),
	confirmTwoFactor: async (code: string) => (await http<{ codes: string[] }>("POST", "/api/account/two-factor/confirm", { code })).codes,
	removeTwoFactor: (password: string) => http<null>("POST", "/api/account/two-factor/remove", { password }),
	renewRecoveryCodes: async (password: string) => (await http<{ codes: string[] }>("POST", "/api/account/recovery-codes", { password })).codes,
	addPasskey: async (name: string, password: string) => {
		const { id, options } = await http<{ id: string; options: unknown }>("POST", "/api/account/passkeys/start", { password });
		const credential = await createPasskey(options);
		return credential && (await http<Passkey>("POST", "/api/account/passkeys", { id, name, credential }));
	},
	removePasskey: (id: number) => http<null>("DELETE", `/api/account/passkeys/${id}`),

	users: () => http<AccountUser[]>("GET", "/api/users"),
	createUser: (name: string, role: Role, password?: string) => http<AccountUser>("POST", "/api/users", { name, role, password }),
	updateUser: (id: number, patch: UserPatch) => http<AccountUser>("PATCH", `/api/users/${id}`, patch),
	deleteUser: (id: number) => http<null>("DELETE", `/api/users/${id}`),
	resetSignInMethods: (id: number) => http<null>("DELETE", `/api/users/${id}/sign-in-methods`)
};
