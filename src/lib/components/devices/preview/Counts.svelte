<script lang="ts">
	import Glyph from "./Glyph.svelte";

	let { folders, files, size }: { folders: number; files: number; size: number } = $props();
</script>

<span class="inline-flex items-center whitespace-pre" style="font-family:'Droid Sans Mono','DejaVu Sans Mono',monospace;font-size:{size}px">
	{#if folders}{folders}{" "}<Glyph name="folder" width={size * 0.9} style="margin:0 {size * 0.1}px" />{" "}{/if}{files}{" "}<Glyph name="file" width={size * 0.86} style="margin-left:{size * 0.1}px" />
</span>
