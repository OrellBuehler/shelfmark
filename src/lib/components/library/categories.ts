import Barcode from "@lucide/svelte/icons/barcode";
import BookHeadphones from "@lucide/svelte/icons/book-headphones";
import BookmarkCheck from "@lucide/svelte/icons/bookmark-check";
import Building from "@lucide/svelte/icons/building";
import Cloud from "@lucide/svelte/icons/cloud";
import FileType from "@lucide/svelte/icons/file-type";
import Languages from "@lucide/svelte/icons/languages";
import Layers from "@lucide/svelte/icons/layers";
import Mic from "@lucide/svelte/icons/mic";
import Star from "@lucide/svelte/icons/star";
import Tag from "@lucide/svelte/icons/tag";
import Users from "@lucide/svelte/icons/users";

const KNOWN: Record<string, { label: string; icon: typeof Users }> = {
	status: { label: "Reading status", icon: BookmarkCheck },
	audio: { label: "Formats owned", icon: BookHeadphones },
	authors: { label: "Authors", icon: Users },
	narrators: { label: "Narrators", icon: Mic },
	series: { label: "Series", icon: Layers },
	tags: { label: "Tags", icon: Tag },
	publisher: { label: "Publishers", icon: Building },
	publishers: { label: "Publishers", icon: Building },
	languages: { label: "Languages", icon: Languages },
	formats: { label: "Formats", icon: FileType },
	rating: { label: "Rating", icon: Star },
	identifiers: { label: "Identifiers", icon: Barcode },
	accounts: { label: "Audible accounts", icon: Cloud }
};

export const category = (key: string) => KNOWN[key] ?? { label: key, icon: Tag };
