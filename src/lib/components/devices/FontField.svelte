<script lang="ts">
	import ChevronDown from "@lucide/svelte/icons/chevron-down";
	import { tick } from "svelte";
	import { cn } from "#lib/utils";

	let {
		id,
		value = $bindable(""),
		options,
		placeholder,
		onchange
	}: {
		id: string;
		value?: string;
		options: string[];
		placeholder: string;
		onchange?: () => void;
	} = $props();

	let open = $state(false);
	let typed = $state(false);
	let active = $state(-1);
	let input = $state<HTMLInputElement | null>(null);
	let list = $state<HTMLUListElement | null>(null);

	const items = $derived.by(() => {
		const query = typed ? String(value ?? "").trim().toLowerCase() : "";
		return query ? options.filter((o) => o.toLowerCase().includes(query)) : options;
	});
	const shown = $derived(open && items.length > 0);
	const listId = $derived(`${id}-options`);

	async function reveal() {
		await tick();
		list?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
	}

	function show() {
		if (open) return;
		open = true;
		typed = false;
		active = items.indexOf(value);
		void reveal();
	}

	function hide() {
		open = false;
		typed = false;
		active = -1;
	}

	function pick(option: string) {
		value = option;
		hide();
		onchange?.();
	}

	function onkeydown(e: KeyboardEvent) {
		if (e.key === "ArrowDown" || e.key === "ArrowUp") {
			e.preventDefault();
			if (!shown) show();
			else {
				active = e.key === "ArrowDown" ? (active + 1) % items.length : active <= 0 ? items.length - 1 : active - 1;
				void reveal();
			}
		} else if (e.key === "Enter" && shown) {
			e.preventDefault();
			if (active >= 0) pick(items[active]);
			else hide();
		} else if (e.key === "Escape" && shown) {
			e.preventDefault();
			e.stopPropagation();
			hide();
		}
	}
</script>

<div class="relative">
	<input
		bind:this={input}
		bind:value
		{id}
		{placeholder}
		type="text"
		autocomplete="off"
		spellcheck="false"
		role="combobox"
		aria-expanded={shown}
		aria-controls={listId}
		aria-autocomplete="list"
		aria-activedescendant={shown && active >= 0 ? `${listId}-${active}` : undefined}
		class="h-8 w-full min-w-0 rounded-md border border-input bg-transparent py-1 pr-8 pl-2.5 text-base shadow-xs outline-none transition-[color,box-shadow] placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 md:text-sm dark:bg-input/30"
		onclick={show}
		onblur={hide}
		oninput={() => {
			open = true;
			typed = true;
			active = -1;
		}}
		{onkeydown}
	/>
	{#if options.length}
		<button
			type="button"
			class="absolute top-0 right-0 grid h-8 w-8 place-items-center text-muted-foreground"
			tabindex="-1"
			aria-label="Show fonts"
			onmousedown={(e) => e.preventDefault()}
			onclick={() => {
				const was = open;
				input?.focus();
				if (was) hide();
				else show();
			}}
		>
			<ChevronDown class="size-4" />
		</button>
	{/if}
	{#if shown}
		<ul
			bind:this={list}
			id={listId}
			role="listbox"
			aria-label="Fonts"
			class="thin-scroll absolute top-full left-0 z-50 mt-1 max-h-56 w-full min-w-48 overflow-y-auto rounded-lg bg-popover p-1 text-popover-foreground shadow-lg ring-1 ring-foreground/10"
		>
			{#each items as item, i (item)}
				<!-- svelte-ignore a11y_click_events_have_key_events -->
				<li
					id="{listId}-{i}"
					role="option"
					aria-selected={i === active}
					class={cn("cursor-default truncate rounded-md px-2 py-1.5 text-sm", i === active && "bg-accent text-accent-foreground")}
					onmousedown={(e) => e.preventDefault()}
					onclick={() => pick(item)}
					onmouseenter={() => (active = i)}
				>
					{item}
				</li>
			{/each}
		</ul>
	{/if}
</div>
