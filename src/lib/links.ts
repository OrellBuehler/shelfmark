import { toast } from "svelte-sonner";
import { platform } from "./platform";

export async function openLink(url: string) {
	if (!/^(https?:|mailto:)/i.test(url)) return;
	try {
		await platform.openUrl(url);
	} catch (e) {
		toast.error(`Could not open link: ${typeof e === "string" ? e : (e as Error).message}`);
	}
}

export function saveFile(url: string) {
	const a = document.createElement("a");
	a.href = url;
	a.download = "";
	a.hidden = true;
	document.body.append(a);
	a.click();
	a.remove();
}
