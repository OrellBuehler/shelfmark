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

	users: () => http<AccountUser[]>("GET", "/api/users"),
	createUser: (name: string, role: Role, password?: string) => http<AccountUser>("POST", "/api/users", { name, role, password }),
	updateUser: (id: number, patch: UserPatch) => http<AccountUser>("PATCH", `/api/users/${id}`, patch),
	deleteUser: (id: number) => http<null>("DELETE", `/api/users/${id}`)
};
