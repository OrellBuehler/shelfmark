let loading: Promise<void> | undefined;

export function loadFonts() {
	loading ??= Promise.all([
		import("@fontsource/noto-sans/latin-400.css"),
		import("@fontsource/noto-sans/latin-700.css"),
		import("@fontsource/noto-sans/latin-ext-400.css"),
		import("@fontsource/noto-sans/latin-ext-700.css"),
		import("@fontsource/noto-serif/latin-400.css"),
		import("@fontsource/noto-serif/latin-700.css"),
		import("@fontsource/noto-serif/latin-ext-400.css"),
		import("@fontsource/noto-serif/latin-ext-700.css")
	])
		.then(() =>
			Promise.all(
				["Noto Sans", "Noto Serif"].flatMap((family) =>
					[400, 700].map((weight) => document.fonts.load(`${weight} 20px "${family}"`, "Aa“—Łő"))
				)
			)
		)
		.then(
			() => {},
			() => {}
		);
	return loading;
}

let context: CanvasRenderingContext2D | null | undefined;

export function textWidth(text: string, size: number, weight = 400, family = "Noto Sans") {
	context ??= document.createElement("canvas").getContext("2d");
	if (!context) return text.length * size * 0.55;
	context.font = `${weight} ${size}px "${family}", sans-serif`;
	return context.measureText(text).width;
}

export function wrappedLines(text: string, width: number, size: number, weight = 400) {
	let lines = 0;
	for (const paragraph of text.split("\n")) {
		let line = "";
		lines++;
		for (const word of paragraph.split(/(?<=[\s\-–—])/)) {
			if (line && textWidth((line + word).trimEnd(), size, weight) > width) {
				lines++;
				line = word;
			} else line += word;
		}
	}
	return lines;
}
