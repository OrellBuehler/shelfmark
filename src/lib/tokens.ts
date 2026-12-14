import { http } from "./platform/web";

export interface AccessToken {
	id: number;
	name: string;
	scopes: string[];
	created: number;
	lastUsed: number | null;
	expires: number | null;
}

export const SCOPES: { id: string; label: string; about: string; admin?: boolean }[] = [
	{ id: "read", label: "Read", about: "Search and read books, highlights, reading progress and devices" },
	{ id: "edit", label: "Edit", about: "Change metadata, tags and series, look up metadata, set reading status and ratings" },
	{ id: "send", label: "Send", about: "Send books to devices and to Kindle by email" },
	{ id: "devices", label: "Devices", about: "Remove books from devices and manage reader settings" },
	{ id: "audio", label: "Audiobooks", about: "Read audiobooks and link them to books" },
	{ id: "delete", label: "Delete", about: "Delete books and single formats for good" },
	{ id: "admin", label: "Admin", about: "List the users of this server", admin: true }
];

export const tokens = {
	list: () => http<AccessToken[]>("GET", "/api/account/tokens"),
	create: (name: string, scopes: string[], days: number | null) =>
		http<AccessToken & { token: string }>("POST", "/api/account/tokens", { name, scopes, days }),
	remove: (id: number) => http<null>("DELETE", `/api/account/tokens/${id}`)
};
