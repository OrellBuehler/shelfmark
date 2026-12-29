import type { ConversionReview, Inline, PageRect, ReviewAnswer, ReviewBlock, ReviewChanges, ReviewSheet } from "#lib/api";
import { plain } from "./text";

const WIDTH = 600;
const HEIGHT = 850;
const LINE = 26;

const p = (text: string, style = {}): Inline => ({ text: [text, style] });

const rect = (y: number, lines: number, x = 60, width = 480): PageRect => [x / WIDTH, y / HEIGHT, (x + width) / WIDTH, (y + lines * LINE) / HEIGHT];

function block(page: number, at: PageRect, shape: ReviewBlock["shape"], text: Inline[], more: Partial<ReviewBlock> = {}): ReviewBlock {
	return { shape, text, large: false, boxed: false, id: null, origins: [{ page, rect: at }], ...more };
}

const PICTURES = ["#7aa874", "#d9a441"];

function initial(): ConversionReview {
	return {
		version: "1",
		pages: 4,
		colors: [[178, 34, 34]],
		blocks: [
			block(0, rect(90, 2), { heading: 1 }, [{ page: 1 }, p("The Quiet Garden")]),
			block(0, rect(180, 5), "paragraph", [
				p("A garden needs less work than most people "),
				p("think", { italic: true }),
				p(". It needs the "),
				p("right", { bold: true, color: 0 }),
				p(" work at the right time, and long pauses between.")
			]),
			block(0, rect(330, 2), { heading: 2 }, [p("Before the frost")]),
			block(0, rect(400, 1), "bullet", [p("Cover the roses with fir branches.")]),
			block(0, rect(440, 1), "bullet", [p("Empty the watering cans and tum them over.")]),
			block(0, rect(480, 1), "bullet", [p("Oil the shears.")]),
			block(0, rect(560, 4), "paragraph", [p("Tools that stay outside "), p("rust in one winter", { bold: true }), p(". A dry corner in the shed is enough.")], { boxed: true }),
			{ shape: { page: 2 }, text: [], large: false, boxed: false, id: null, origins: [] },
			block(1, rect(90, 9, 120, 360), { pictures: [{ picture: 0, width: 0.75, alt: "", caption: [p("The upper beds in May.")] }] }, []),
			block(1, rect(400, 5), { table: { header: true, rows: [[[p("Plant")], [p("Sow")], [p("Harvest")]], [[p("Beans")], [p("May")], [p("August")]], [[p("Kale")], [p("June")], [p("November")]]] } }, []),
			block(1, rect(620, 3), "paragraph", [p("Beans like warm soil. If the nights are still cold, wait for a week and sow then.")]),
			block(2, rect(90, 2), { heading: 2 }, [{ page: 3 }, p("Seven rules")]),
			block(2, rect(170, 2), { numbered: 1 }, [p("Water in the morning.")]),
			block(2, rect(230, 2), { numbered: 2 }, [p("Water the soil, not the Ieaves.")]),
			block(2, rect(290, 2), { numbered: 3 }, [p("Leave the last apples for the birds.")]),
			block(2, rect(430, 2), { numbered: 5 }, [p("Never dig when it rains.")]),
			block(2, rect(500, 8, 160, 280), { pictures: [{ picture: 1, width: 0.6, alt: "A yellow sunflower", caption: [] }] }, []),
			block(3, rect(90, 3), "paragraph", [p("A small computer in the shed can water the beds. It only needs to call "), p("water(20)", { code: true }), p(" every morning.")]),
			block(3, rect(200, 4), "code", [p("function water(minutes) {"), "break", p("  open(valve);"), "break", p("  wait(minutes * 60);"), "break", p("}")])
		],
		spots: [
			{ page: 0, rect: rect(440, 1), text: "Empty the watering cans and tum them over.", done: false },
			{ page: 2, rect: rect(230, 2), text: "Water the soil, not the Ieaves.", done: false },
			{ page: 2, rect: rect(360, 2), text: "", done: false }
		]
	};
}

const books = new Map<number, ConversionReview>();

export function mockReview(id: number) {
	if (!books.has(id)) books.set(id, initial());
	return books.get(id)!;
}

export function mockSaveReview(id: number, changes: ReviewChanges) {
	const old = mockReview(id);
	if (changes.version !== old.version) throw "the EPUB was changed in the meantime";
	books.set(id, {
		...old,
		version: String(Number(old.version) + 1),
		blocks: changes.blocks.map((block) => (typeof block === "number" ? old.blocks[block] : block)),
		spots: old.spots.map((spot, at) => ({ ...spot, done: changes.done.includes(at), text: changes.read[at] ?? spot.text }))
	});
}

export function mockAnswer(sheet: ReviewSheet, cost: number): ReviewAnswer {
	const fixes: [string, string][] = [
		["tum them over", "turn them over"],
		["Ieaves", "leaves"]
	];
	const changes = sheet.blocks.flatMap(({ block, text }) =>
		fixes.filter(([old]) => text.includes(old)).map(([old, fresh]) => ({ spot: 1, block, old, new: fresh }))
	);
	const missed = sheet.spots.find((spot) => !spot.text);
	const added = missed ? [{ spot: missed.spot, after: 4, type: "numbered", text: "Talk to the hedgehog, but quietly." }] : [];
	return { changes, added, cost };
}

function lines(text: string, [x0, y0, x1]: PageRect, size: number) {
	const room = ((x1 - x0) * WIDTH) / (size * 0.5);
	const rows = [""];
	for (const word of text.split(" ")) {
		if ((rows.at(-1) + word).length > room) rows.push("");
		rows[rows.length - 1] += `${word} `;
	}
	return rows.map((row, at) => `<text x="${x0 * WIDTH}" y="${y0 * HEIGHT + 19 + at * LINE}" font-size="${size}">${row}</text>`).join("");
}

function drawn({ shape, text, origins }: ReviewBlock) {
	const at = origins[0].rect;
	const [x, y, x1, y1] = [at[0] * WIDTH, at[1] * HEIGHT, at[2] * WIDTH, at[3] * HEIGHT];
	if (typeof shape === "object" && "pictures" in shape) return `<rect x="${x}" y="${y}" width="${x1 - x}" height="${y1 - y}" fill="${PICTURES[shape.pictures[0].picture]}"/>`;
	if (typeof shape === "object" && "table" in shape) {
		const row = (y1 - y) / shape.table.rows.length;
		return shape.table.rows
			.flatMap((cells, r) => cells.map((cell, c) => lines(words(cell), [(x + c * 160) / WIDTH, (y + r * row) / HEIGHT, 1, 1], 17)))
			.join("");
	}
	if (shape === "code") {
		const rows = text.filter((inline) => typeof inline === "object" && "text" in inline);
		return rows
			.map(({ text: [row] }, at) => `<text x="${x}" y="${y + 19 + at * LINE}" font-size="15" font-family="monospace" xml:space="preserve">${row}</text>`)
			.join("");
	}
	const mark = shape === "bullet" ? "• " : typeof shape === "object" && "numbered" in shape ? `${shape.numbered}. ` : "";
	return lines(mark + words(text), at, typeof shape === "object" && "heading" in shape ? 28 : 17);
}

function words(text: Inline[]) {
	return plain(text)
		.map((inline) => (typeof inline === "object" && "text" in inline ? inline.text[0] : ""))
		.join("")
		.replace("tum them", "turn them")
		.replace("Ieaves", "leaves");
}

export function reviewImage(kind: string, index: number) {
	const picture = `<svg xmlns="http://www.w3.org/2000/svg" width="360" height="234"><rect width="360" height="234" fill="${PICTURES[index]}"/></svg>`;
	const page = initial().blocks.filter((block) => block.origins[0]?.page === index);
	const missed = index === 2 ? lines("4. Talk to the hedgehog, but quietly.", rect(360, 2), 17) : "";
	const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${WIDTH * 2}" height="${HEIGHT * 2}" viewBox="0 0 ${WIDTH} ${HEIGHT}" font-family="Georgia, serif"><rect width="100%" height="100%" fill="#fffdf6"/>${page.map(drawn).join("")}${missed}</svg>`;
	return `data:image/svg+xml,${encodeURIComponent(kind === "picture" ? picture : svg)}`;
}
