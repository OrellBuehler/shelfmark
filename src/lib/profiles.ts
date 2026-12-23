import { http, httpUpload } from "./platform/web";

export interface ReaderSettings {
	sleep?: {
		show?: string;
		wallpaper?: number;
		message?: string;
		text?: string;
		background?: string;
		fit?: string;
	};
	library?: {
		flat?: boolean;
		sort?: string;
		reverse?: boolean;
		hidden?: boolean;
		unsupported?: boolean;
		view?: string;
	};
	reading?: {
		font?: string;
		size?: number;
		spacing?: number;
		margin?: number;
		night?: boolean;
		clock12?: boolean;
	};
	device?: {
		suspend?: number;
		light?: number;
		warmth?: number;
		language?: string;
	};
	files?: {
		folders?: string;
		collections?: string;
	};
	dictionaries?: {
		use?: { name: string; catalogue?: { from: string; to: string } }[];
		fuzzy?: boolean;
	};
}

export interface Profile {
	id: number;
	name: string;
	settings: ReaderSettings;
	updated: number;
}

export interface Wallpaper {
	id: number;
	name: string;
	size: number;
}

export interface Profiles {
	profiles: Profile[];
	wallpapers: Wallpaper[];
	devices: { id: number; profile: number | null; applied: number | null }[];
}

export const profiles = {
	list: () => http<Profiles>("GET", "/api/account/profiles"),
	save: (id: number | null, name: string, settings: ReaderSettings) =>
		http<Profile>(id === null ? "POST" : "PUT", id === null ? "/api/account/profiles" : `/api/account/profiles/${id}`, { name, settings }),
	remove: (id: number) => http<null>("DELETE", `/api/account/profiles/${id}`),
	assign: (device: number, profile: number | null) => http<null>("PUT", `/api/account/devices/${device}/profile`, { profile }),
	upload: (file: File, name: string) => httpUpload<Wallpaper>(`/api/account/wallpapers?name=${encodeURIComponent(name)}`, file),
	discard: (id: number) => http<null>("DELETE", `/api/account/wallpapers/${id}`),
	picture: (id: number) => `/api/account/wallpapers/${id}`
};
