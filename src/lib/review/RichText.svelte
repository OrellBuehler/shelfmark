<script lang="ts">
	import type { Inline } from "#lib/api";
	import { cn } from "#lib/utils.js";
	import { aroundCaret, fromNodes, isBlank, lengthOf, pagesIn, plain, putCaret, toNodes, type Color } from "./text";

	let {
		text,
		colors,
		label,
		placeholder = "",
		unstyled = false,
		lines = false,
		caret = null,
		class: className,
		onwrite,
		onselect,
		onsplit,
		onmerge
	}: {
		text: Inline[];
		colors: Color[];
		label: string;
		placeholder?: string;
		unstyled?: boolean;
		lines?: boolean;
		caret?: { offset: number } | null;
		class?: string;
		onwrite: (text: Inline[]) => void;
		onselect: () => void;
		onsplit?: (before: Inline[], after: Inline[]) => void;
		onmerge?: () => void;
	} = $props();

	let root: HTMLElement;
	let written: Inline[] | null = null;

	$effect(() => {
		if (text === written) return;
		written = text;
		const at = document.activeElement === root ? aroundCaret(root) : null;
		root.replaceChildren(toNodes(text, colors));
		if (at) putCaret(root, lengthOf(at.before));
	});

	$effect(() => {
		if (caret) putCaret(root, caret.offset);
	});

	function oninput() {
		const now = fromNodes(root);
		const kept = new Set(pagesIn(now).map((mark) => mark.page));
		const next = [...now, ...pagesIn(text).filter((mark) => !kept.has(mark.page))];
		written = unstyled ? plain(next) : next;
		onwrite(written);
	}

	function onkeydown(e: KeyboardEvent) {
		if (e.isComposing) return;
		if (e.key === "Enter" && !e.ctrlKey && !e.metaKey) {
			e.preventDefault();
			const at = aroundCaret(root);
			if (onsplit && !e.shiftKey && at) onsplit(at.before, at.after);
			else document.execCommand("insertLineBreak");
		} else if (e.key === "Backspace" && onmerge) {
			const at = aroundCaret(root);
			if (!at?.collapsed || lengthOf(at.before) || at.before.includes("break")) return;
			e.preventDefault();
			onmerge();
		} else if (unstyled && (e.ctrlKey || e.metaKey) && /^[biu]$/i.test(e.key)) {
			e.preventDefault();
		}
	}

	function onpaste(e: ClipboardEvent) {
		e.preventDefault();
		const pasted = e.clipboardData?.getData("text/plain") ?? "";
		const parts = lines ? pasted.split(/\r?\n/) : [pasted.replace(/\s+/g, " ")];
		for (const [at, part] of parts.entries()) {
			if (at) document.execCommand("insertLineBreak");
			if (part) document.execCommand("insertText", false, part);
		}
	}
</script>

<div
	bind:this={root}
	contenteditable="true"
	role="textbox"
	tabindex="0"
	aria-multiline="true"
	aria-label={label}
	data-placeholder={placeholder}
	class={cn("text min-h-[1lh] min-w-4 whitespace-pre-wrap outline-none select-text", isBlank(text) && !pagesIn(text).length && "blank", className)}
	{oninput}
	{onkeydown}
	{onpaste}
	ondrop={(e) => e.preventDefault()}
	onfocus={onselect}
></div>

<style>
	.blank::before {
		content: attr(data-placeholder);
		display: block;
		height: 0;
		color: var(--muted-foreground);
		pointer-events: none;
	}
	.text :global(b) {
		font-weight: 700;
	}
	.text :global(code) {
		font-size: 0.9em;
	}
	.text :global([data-page]) {
		margin-inline: 0.15em;
		padding-inline: 0.35em;
		border-radius: 0.3em;
		background: var(--muted);
		color: var(--muted-foreground);
		font-size: 0.7em;
		font-weight: 500;
		vertical-align: 0.15em;
		user-select: none;
	}
</style>
