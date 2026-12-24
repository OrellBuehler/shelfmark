import { coverUrl, showsAudioCover, type BookSummary, type CoverRef } from "./api";
import { hashString } from "./format";
import { platform } from "./platform";

const cache = new Map<string, string>();

function esc(s: string) {
	return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

function wrap(text: string, max: number, lines: number): string[] {
	const out: string[] = [];
	let cur = "";
	for (const w of text.split(/\s+/)) {
		if ((cur + " " + w).trim().length > max && cur) {
			out.push(cur);
			cur = w;
		} else cur = (cur + " " + w).trim();
	}
	if (cur) out.push(cur);
	if (out.length > lines) {
		out.length = lines;
		out[lines - 1] += "…";
	}
	return out;
}

const PALETTES = [
	["#1d2b53", "#f2a33a", "#f7efe0"],
	["#ead9bf", "#d4552f", "#17323a"],
	["#0d4f4a", "#f0b64a", "#f2efe2"],
	["#f2c33c", "#6a2f86", "#2b1a4a"],
	["#c7372c", "#ffd9ad", "#fff3e6"],
	["#bcdae8", "#2a6f97", "#12324a"],
	["#2f6135", "#f08a5b", "#f6efcf"],
	["#eae1f4", "#ef7f5e", "#2f1d4c"],
	["#3a2418", "#e8b65f", "#f5e6c4"],
	["#f4b4a4", "#9a2f55", "#3c1230"],
	["#d6e0d0", "#41795c", "#16261d"],
	["#20242d", "#57bfd3", "#eef1f5"]
];

export function generatedCover(title: string, author: string, seed: number): string {
	const key = `${seed}|${title}|${author}`;
	const hit = cache.get(key);
	if (hit) return hit;
	const [bg, accent, ink] = PALETTES[seed % PALETTES.length];
	const variant = (seed >>> 9) % 5;
	let art = "";
	if (variant === 0) {
		art = `<circle cx="100" cy="190" r="62" fill="${accent}"/><circle cx="100" cy="190" r="36" fill="${bg}"/>`;
	} else if (variant === 1) {
		for (let i = 0; i < 9; i++)
			art += `<rect x="${-20 + i * 28}" y="150" width="12" height="200" transform="rotate(25 100 200)" fill="${accent}" opacity="${0.4 + (i % 3) * 0.3}"/>`;
	} else if (variant === 2) {
		art = `<circle cx="140" cy="165" r="26" fill="${accent}"/><path d="M0 215 Q50 175 100 210 T200 200 V300 H0Z" fill="${accent}" opacity=".55"/><path d="M0 245 Q60 215 110 242 T200 235 V300 H0Z" fill="${ink}" opacity=".35"/>`;
	} else if (variant === 3) {
		for (let r = 0; r < 4; r++)
			for (let c = 0; c < 7; c++)
				art += `<circle cx="${28 + c * 24}" cy="${168 + r * 22}" r="${3 + ((r + c) % 3) * 2}" fill="${accent}"/>`;
	} else {
		art = `<circle cx="100" cy="166" r="18" fill="${accent}"/><polygon points="70,170 128,250 12,250" fill="${accent}" opacity=".6"/><polygon points="132,186 188,250 76,250" fill="${ink}" opacity=".45"/>`;
	}
	const lines = wrap(title, 13, 4);
	const tspans = lines
		.map((l, i) => `<tspan x="100" dy="${i === 0 ? 0 : 25}">${esc(l)}</tspan>`)
		.join("");
	const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 300"><rect width="200" height="300" fill="${bg}"/>${art}<rect y="258" width="200" height="42" fill="${bg}"/><text x="100" y="48" text-anchor="middle" font-family="Georgia,'Times New Roman',serif" font-weight="700" font-size="22" fill="${ink}">${tspans}</text><text x="100" y="278" text-anchor="middle" font-family="Georgia,serif" font-size="10.5" letter-spacing="1.6" fill="${ink}">${esc(author.toUpperCase().slice(0, 28))}</text></svg>`;
	const uri = `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
	if (cache.size > 4000) cache.clear();
	cache.set(key, uri);
	return uri;
}

export function generatedSquareCover(title: string, author: string, seed: number): string {
	const key = `sq|${seed}|${title}|${author}`;
	const hit = cache.get(key);
	if (hit) return hit;
	const [bg, accent, ink] = PALETTES[seed % PALETTES.length];
	let bars = "";
	for (let i = 0; i < 26; i++) {
		const h = 14 + ((seed >>> (i % 16)) % 7) * 9 + ((i * 37) % 23);
		bars += `<rect x="${20 + i * 10}" y="${200 - h / 2}" width="5" height="${h}" rx="2.5" fill="${accent}"/>`;
	}
	const lines = wrap(title, 16, 3);
	const tspans = lines.map((l, i) => `<tspan x="150" dy="${i === 0 ? 0 : 27}">${esc(l)}</tspan>`).join("");
	const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 300"><rect width="300" height="300" fill="${bg}"/>${bars}<text x="150" y="58" text-anchor="middle" font-family="Georgia,'Times New Roman',serif" font-weight="700" font-size="24" fill="${ink}">${tspans}</text><text x="150" y="276" text-anchor="middle" font-family="Georgia,serif" font-size="11" letter-spacing="1.6" fill="${ink}">${esc(author.toUpperCase().slice(0, 34))}</text></svg>`;
	const uri = `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
	if (cache.size > 4000) cache.clear();
	cache.set(key, uri);
	return uri;
}

export function coverSrc(book: CoverRef & Pick<BookSummary, "title" | "authors">, width = 400): string {
	if (!import.meta.env.DEV || platform.kind !== "mock") return coverUrl(book, width);
	const seed = hashString(book.title + book.id);
	if (showsAudioCover(book)) return generatedSquareCover(book.title, book.authors[0] ?? "", seed);
	return generatedCover(book.title, book.authors[0] ?? "", seed);
}

export function placeholderHue(title: string): number {
	return hashString(title) % 360;
}
