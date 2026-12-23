<script lang="ts" module>
	import type { BookId } from "#lib/api";
	import { generatedCover } from "#lib/covers";
	import { hashString } from "#lib/format";
	import { platform } from "#lib/platform";

	export function coverOf(id: BookId, title: string, author: string, width: number) {
		if (platform.kind === "mock") return generatedCover(title, author, hashString(title + id));
		return `${platform.coverUrl(String(id))}?w=${width}`;
	}
</script>

<script lang="ts">
	import type { Snippet } from "svelte";

	let {
		src,
		width,
		height,
		border,
		night = false,
		fallback,
		marks
	}: {
		src: string | null;
		width: number;
		height: number;
		border: number;
		night?: boolean;
		fallback: Snippet;
		marks?: Snippet<[number, number]>;
	} = $props();

	let natural = $state({ src: "", width: 0, height: 0 });
	let broken = $state("");

	const size = $derived.by(() => {
		if (natural.src !== src || !natural.width) return null;
		const factor = Math.min(width / natural.width, height / natural.height);
		return { width: Math.floor(natural.width * factor), height: Math.floor(natural.height * factor) };
	});
	const box = $derived({ width: (size?.width ?? width) + 2 * border, height: (size?.height ?? height) + 2 * border });
</script>

{#if !src || broken === src}
	{@render fallback()}
{:else}
	<div class={["relative shrink-0", size ? "bg-black" : "invisible"]} style="width:{box.width}px;height:{box.height}px">
		<img
			{src}
			alt=""
			class="absolute block max-w-none"
			style="left:{border}px;top:{border}px;width:{box.width - 2 * border}px;height:{box.height - 2 * border}px;{night ? 'filter:invert(1)' : ''}"
			onload={(e) => (natural = { src, width: (e.currentTarget as HTMLImageElement).naturalWidth, height: (e.currentTarget as HTMLImageElement).naturalHeight })}
			onerror={() => (broken = src)}
		/>
		{#if size}{@render marks?.(box.width, box.height)}{/if}
	</div>
{/if}
