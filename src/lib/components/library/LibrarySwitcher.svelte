<script lang="ts">
	import Check from "@lucide/svelte/icons/check";
	import ChevronsUpDown from "@lucide/svelte/icons/chevrons-up-down";
	import FolderOpen from "@lucide/svelte/icons/folder-open";
	import FolderPlus from "@lucide/svelte/icons/folder-plus";
	import * as DropdownMenu from "#lib/components/ui/dropdown-menu";
	import { platform } from "#lib/platform";
	import { lib } from "#lib/stores/library.svelte";
	import AppIcon from "./AppIcon.svelte";
</script>

{#snippet name()}
	<AppIcon class="size-7 shrink-0 rounded-lg" />
	{#if lib.sidebarOpen}<span class="min-w-0 flex-1 truncate text-[15px] font-bold">{lib.info?.name ?? "Library"}</span>{/if}
{/snippet}

{#if !platform.caps.switchLibrary}
	<div class="flex h-10 min-w-0 flex-1 items-center gap-2.5 px-1.5">{@render name()}</div>
{:else}
	<DropdownMenu.Root onOpenChange={(o) => o && lib.refreshRecents()}>
		<DropdownMenu.Trigger>
			{#snippet child({ props })}
				<button
					{...props}
					type="button"
					aria-label="Switch library"
					title={lib.info?.path}
					class="flex h-10 min-w-0 flex-1 items-center gap-2.5 rounded-lg px-1.5 text-left outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring aria-expanded:bg-accent"
				>
					{@render name()}
					{#if lib.sidebarOpen}<ChevronsUpDown class="size-4 shrink-0 text-muted-foreground" />{/if}
				</button>
			{/snippet}
		</DropdownMenu.Trigger>
		<DropdownMenu.Content align="start" class="w-72">
			<DropdownMenu.Label class="px-2 py-1 text-xs font-normal text-muted-foreground">Libraries</DropdownMenu.Label>
			{#each lib.recents as r (r.path)}
				{@const current = r.path === lib.info?.path}
				<DropdownMenu.Item onSelect={() => !current && lib.openLibrary(r.path)} class="items-start gap-2">
					<div class="min-w-0 flex-1">
						<div class="truncate text-sm font-medium">{r.name}</div>
						<div class="truncate text-[11px] text-muted-foreground">{r.path}</div>
					</div>
					{#if current}<Check class="mt-0.5 size-4 text-primary" />{/if}
				</DropdownMenu.Item>
			{/each}
			<DropdownMenu.Separator />
			<DropdownMenu.Item onSelect={() => lib.pickAndOpen(false)}><FolderOpen />Open another library…</DropdownMenu.Item>
			<DropdownMenu.Item onSelect={() => lib.pickAndOpen(true)}><FolderPlus />Create new library…</DropdownMenu.Item>
		</DropdownMenu.Content>
	</DropdownMenu.Root>
{/if}
