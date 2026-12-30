import ChartColumn from "@lucide/svelte/icons/chart-column";
import Compass from "@lucide/svelte/icons/compass";
import Highlighter from "@lucide/svelte/icons/highlighter";
import LibraryBig from "@lucide/svelte/icons/library-big";
import Tablet from "@lucide/svelte/icons/tablet";
import { platform } from "#lib/platform";
import type { Page } from "#lib/stores/library.svelte";

export function pages(): { value: Page; label: string; icon: typeof Compass }[] {
	return [
		{ value: "library", label: "Library", icon: LibraryBig },
		{ value: "discover", label: "Discover", icon: Compass },
		{ value: "highlights", label: "Highlights", icon: Highlighter },
		...(platform.caps.kindle
			? [
					{ value: "reading" as const, label: "Reading", icon: ChartColumn },
					{ value: "devices" as const, label: "Devices", icon: Tablet }
				]
			: [])
	];
}
