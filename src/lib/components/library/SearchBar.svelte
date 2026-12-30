<script lang="ts">
	import BookmarkPlus from "@lucide/svelte/icons/bookmark-plus";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import Search from "@lucide/svelte/icons/search";
	import X from "@lucide/svelte/icons/x";
	import { Button } from "#lib/components/ui/button";
	import * as Popover from "#lib/components/ui/popover";
	import { phone } from "#lib/phone";
	import { session } from "#lib/platform/session.svelte";
	import { inside } from "#lib/stores/inside.svelte";
	import { lib } from "#lib/stores/library.svelte";
	import { cn } from "#lib/utils";
	import IconButton from "./IconButton.svelte";

	let input = $state<HTMLInputElement | null>(null);
	let focused = $state(false);
	let saveName = $state("");
	let saveOpen = $state(false);

	const searching = $derived(lib.inside ? inside.asked !== lib.text && !inside.failed : lib.loading && lib.loaded);

	$effect(() => {
		lib.searchEl = input;
		return () => {
			lib.searchEl = null;
		};
	});

	function onkeydown(e: KeyboardEvent) {
		if (e.key === "Escape") {
			if (lib.text) lib.clearText();
			else input?.blur();
			e.preventDefault();
		} else if (!lib.inside && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
			input?.blur();
			lib.move(0, e.key === "ArrowDown" ? 1 : -1, false);
			e.preventDefault();
		}
	}

	async function save() {
		saveOpen = false;
		await lib.saveCurrentSearch(saveName);
		saveName = "";
	}
</script>

<div class="relative flex min-w-0 flex-1 items-center">
	{#if searching}
		<LoaderCircle class="pointer-events-none absolute left-3 size-4 animate-spin text-muted-foreground" />
	{:else}
		<Search class="pointer-events-none absolute left-3 size-4 text-muted-foreground" />
	{/if}
	<input
		bind:this={input}
		value={lib.text}
		oninput={(e) => lib.setText(e.currentTarget.value)}
		onfocus={() => (focused = true)}
		onblur={() => (focused = false)}
		{onkeydown}
		placeholder={lib.scope === "audiobooks" ? "Search audiobooks" : "Search books"}
		aria-label={lib.scope === "audiobooks" ? "Search audiobooks" : "Search books"}
		spellcheck="false"
		autocomplete="off"
		class={cn("h-10 w-full min-w-0 rounded-lg border border-transparent bg-card pl-10 text-sm outline-none select-text placeholder:text-muted-foreground focus-visible:border-ring focus-visible:bg-background focus-visible:ring-3 focus-visible:ring-ring/30", lib.text || lib.savedQuery ? "pr-20" : "pr-10 phone:pr-3")}
	/>
	<div class="absolute right-1 flex items-center gap-0.5">
		{#if lib.text}
			<IconButton label="Clear search" shortcut="Esc" icon={X} onclick={() => lib.clearText()} />
		{:else if !focused && !phone.current}
			<kbd class="mr-1.5 rounded border bg-background px-1.5 text-[10px] font-medium text-muted-foreground">/</kbd>
		{/if}
		{#if session.isAdmin && lib.savedQuery && !lib.inside}
			<Popover.Root bind:open={saveOpen}>
				<Popover.Trigger>
					{#snippet child({ props })}
						<IconButton {...props} label="Save this search" icon={BookmarkPlus} />
					{/snippet}
				</Popover.Trigger>
				<Popover.Content align="end" collisionPadding={12} class="w-80 max-w-[calc(100vw-1.5rem)] p-3">
					<form
						class="flex gap-2"
						onsubmit={(e) => {
							e.preventDefault();
							void save();
						}}
					>
						<input
							bind:value={saveName}
							placeholder="Name this search"
							aria-label="Saved search name"
							class="h-9 min-w-0 flex-1 rounded-md border border-input bg-transparent px-2.5 text-sm outline-none select-text focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/30"
						/>
						<Button type="submit" disabled={!saveName.trim()}>Save</Button>
					</form>
				</Popover.Content>
			</Popover.Root>
		{/if}
	</div>
</div>
