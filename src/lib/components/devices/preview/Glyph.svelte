<script lang="ts" module>
	import ArrowBigUp from "@lucide/svelte/icons/arrow-big-up";
	import ChevronLeft from "@lucide/svelte/icons/chevron-left";
	import ChevronRight from "@lucide/svelte/icons/chevron-right";
	import ChevronsLeft from "@lucide/svelte/icons/chevrons-left";
	import ChevronsRight from "@lucide/svelte/icons/chevrons-right";
	import File from "@lucide/svelte/icons/file";
	import Folder from "@lucide/svelte/icons/folder";
	import House from "@lucide/svelte/icons/house";
	import Image from "@lucide/svelte/icons/image";
	import Info from "@lucide/svelte/icons/info";
	import Menu from "@lucide/svelte/icons/menu";
	import Plus from "@lucide/svelte/icons/plus";
	import Scan from "@lucide/svelte/icons/scan";
	import Watch from "@lucide/svelte/icons/watch";
	import X from "@lucide/svelte/icons/x";

	const GLYPHS = {
		home: { icon: House, box: [83, 83], size: [78, 78], stroke: 3 },
		plus: { icon: Plus, box: [83, 83], size: [103, 103], stroke: 6 },
		menu: { icon: Menu, box: [83, 83], size: [96, 96], stroke: 5 },
		close: { icon: X, box: [83, 83], size: [106, 106], stroke: 6 },
		info: { icon: Info, box: [83, 83], size: [68, 68], stroke: 3.5 },
		up: { icon: ArrowBigUp, box: [30, 40], size: [43, 61], stroke: 1, filled: true },
		folder: { icon: Folder, box: [26, 21], size: [30, 30], stroke: 2 },
		file: { icon: File, box: [25, 29], size: [34, 34], stroke: 2 },
		picture: { icon: Image, box: [24, 24], size: [24, 24], stroke: 1 },
		scan: { icon: Scan, box: [42, 42], size: [40, 40], stroke: 2.5 },
		clock: { icon: Watch, box: [24, 30], size: [36, 36], stroke: 2 },
		next: { icon: ChevronRight, box: [34, 56], size: [104, 104], stroke: 6 },
		prev: { icon: ChevronLeft, box: [34, 56], size: [104, 104], stroke: 6 },
		last: { icon: ChevronsRight, box: [50, 56], size: [112, 112], stroke: 6 },
		first: { icon: ChevronsLeft, box: [50, 56], size: [112, 112], stroke: 6 }
	};

	export type GlyphName = keyof typeof GLYPHS;
</script>

<script lang="ts">
	let { name, width, color = "#000", class: className, style = "" }: { name: GlyphName; width: number; color?: string; class?: string; style?: string } = $props();

	const glyph: (typeof GLYPHS)[GlyphName] & { filled?: boolean } = $derived(GLYPHS[name]);
	const unit = $derived(width / glyph.box[0]);
	const Icon = $derived(glyph.icon);
</script>

<span class={["inline-flex shrink-0 items-center justify-center", className]} style="width:{width}px;height:{glyph.box[1] * unit}px;{style}">
	<Icon
		width={glyph.size[0] * unit}
		height={glyph.size[1] * unit}
		strokeWidth={glyph.stroke * unit}
		absoluteStrokeWidth
		{color}
		fill={glyph.filled ? color : "none"}
		preserveAspectRatio="none"
		class="max-w-none shrink-0"
	/>
</span>
