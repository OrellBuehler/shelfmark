<script lang="ts">
	import ChartColumn from "@lucide/svelte/icons/chart-column";
	import { mode, setMode } from "mode-watcher";
	import CircleUser from "@lucide/svelte/icons/circle-user";
	import Compass from "@lucide/svelte/icons/compass";
	import LayoutGrid from "@lucide/svelte/icons/layout-grid";
	import LibraryBig from "@lucide/svelte/icons/library-big";
	import LogOut from "@lucide/svelte/icons/log-out";
	import Monitor from "@lucide/svelte/icons/monitor";
	import Moon from "@lucide/svelte/icons/moon";
	import PanelLeft from "@lucide/svelte/icons/panel-left";
	import PanelRight from "@lucide/svelte/icons/panel-right";
	import Plus from "@lucide/svelte/icons/plus";
	import Settings from "@lucide/svelte/icons/settings";
	import Sun from "@lucide/svelte/icons/sun";
	import Table2 from "@lucide/svelte/icons/table-2";
	import Tablet from "@lucide/svelte/icons/tablet-smartphone";
	import TabletSmartphone from "@lucide/svelte/icons/tablet";
	import UserCog from "@lucide/svelte/icons/user-cog";
	import { Button } from "#lib/components/ui/button";
	import * as DropdownMenu from "#lib/components/ui/dropdown-menu";
	import { Slider } from "#lib/components/ui/slider";
	import { platform } from "#lib/platform";
	import { session } from "#lib/platform/session.svelte";
	import { lib, type Page } from "#lib/stores/library.svelte";
	import IconButton from "./IconButton.svelte";
	import LibrarySwitcher from "./LibrarySwitcher.svelte";
	import ScopeSwitch from "./ScopeSwitch.svelte";
	import SearchBar from "./SearchBar.svelte";
	import SortMenu from "./SortMenu.svelte";

	const pages = $derived<{ value: Page; label: string; icon: typeof Compass }[]>([
		{ value: "library", label: "Library", icon: LibraryBig },
		{ value: "discover", label: "Discover", icon: Compass },
		...(platform.caps.kindle
			? [
					{ value: "reading" as const, label: "Reading", icon: ChartColumn },
					{ value: "devices" as const, label: "Devices", icon: TabletSmartphone }
				]
			: [])
	]);
	const inLibrary = $derived(lib.page === "library");
</script>

<header class="flex h-12 shrink-0 items-center gap-1.5 border-b bg-background px-2">
	{#if inLibrary}
		<IconButton
			label={lib.sidebarOpen ? "Hide sidebar" : "Show sidebar"}
			shortcut="Ctrl+B"
			icon={PanelLeft}
			onclick={() => (lib.sidebarOpen = !lib.sidebarOpen)}
			aria-pressed={lib.sidebarOpen}
		/>
	{/if}
	<LibrarySwitcher />
	<div class="flex shrink-0 items-center rounded-md bg-muted/70 p-0.5" role="group" aria-label="Page">
		{#each pages as p (p.value)}
			{@const on = lib.page === p.value}
			<IconButton
				label={p.label}
				icon={p.icon}
				size="xs"
				variant={on ? "secondary" : "ghost"}
				class={on ? "bg-background shadow-xs hover:bg-background" : ""}
				aria-pressed={on}
				onclick={() => (lib.page = p.value)}
			>
				<span class="hidden md:inline">{p.label}</span>
			</IconButton>
		{/each}
	</div>
	<div class="mx-1 flex min-w-0 max-w-xl flex-1 items-center">
		{#if inLibrary}<SearchBar />{/if}
	</div>
	<div class="ml-auto flex shrink-0 items-center gap-1">
		<ScopeSwitch />
		{#if inLibrary}
			<SortMenu />
			<div class="flex items-center rounded-md bg-muted/70 p-0.5" role="group" aria-label="View">
				<IconButton
					label="Cover grid"
					icon={LayoutGrid}
					size="icon-xs"
					variant={lib.view === "grid" ? "secondary" : "ghost"}
					class={lib.view === "grid" ? "bg-background shadow-xs hover:bg-background" : ""}
					aria-pressed={lib.view === "grid"}
					onclick={() => (lib.view = "grid")}
				/>
				<IconButton
					label="Table"
					icon={Table2}
					size="icon-xs"
					variant={lib.view === "table" ? "secondary" : "ghost"}
					class={lib.view === "table" ? "bg-background shadow-xs hover:bg-background" : ""}
					aria-pressed={lib.view === "table"}
					onclick={() => (lib.view = "table")}
				/>
			</div>
			{#if lib.view === "grid"}
				<div class="hidden w-24 items-center px-2 xl:flex" title="Cover size">
					<Slider type="single" bind:value={lib.coverSize} min={110} max={280} step={2} aria-label="Cover size" />
				</div>
			{/if}
		{/if}
		{#if session.isAdmin}
			<Button size="sm" class="gap-1.5 px-2.5" onclick={() => lib.pickAndAdd()}>
				<Plus />
				<span class="hidden xl:inline">Add books</span>
				<span class="sr-only xl:hidden">Add books</span>
			</Button>
		{/if}
		{#if platform.caps.devices}
			<IconButton label="Devices" icon={Tablet} onclick={() => (lib.devicesOpen = true)} />
		{/if}
		<IconButton
			label="Settings"
			icon={Settings}
			variant={lib.page === "settings" ? "secondary" : "ghost"}
			aria-pressed={lib.page === "settings"}
			onclick={() => (lib.page = lib.page === "settings" ? "library" : "settings")}
		/>
		<DropdownMenu.Root>
			<DropdownMenu.Trigger>
				{#snippet child({ props })}
					<IconButton {...props} label="Theme" icon={mode.current === "dark" ? Moon : Sun} />
				{/snippet}
			</DropdownMenu.Trigger>
			<DropdownMenu.Content align="end" class="w-36">
				<DropdownMenu.Item onSelect={() => setMode("light")}><Sun />Light</DropdownMenu.Item>
				<DropdownMenu.Item onSelect={() => setMode("dark")}><Moon />Dark</DropdownMenu.Item>
				<DropdownMenu.Item onSelect={() => setMode("system")}><Monitor />System</DropdownMenu.Item>
			</DropdownMenu.Content>
		</DropdownMenu.Root>
		{#if inLibrary}
			<IconButton
				label={lib.detailsOpen ? "Hide details" : "Show details"}
				shortcut="I"
				icon={PanelRight}
				onclick={() => (lib.detailsOpen = !lib.detailsOpen)}
				aria-pressed={lib.detailsOpen}
			/>
		{/if}
		{#if platform.caps.accounts && session.user}
			<DropdownMenu.Root>
				<DropdownMenu.Trigger>
					{#snippet child({ props })}
						<IconButton {...props} label="Account" icon={CircleUser} />
					{/snippet}
				</DropdownMenu.Trigger>
				<DropdownMenu.Content align="end" class="w-52">
					<DropdownMenu.Label class="px-2 py-1.5 font-normal">
						<span class="block truncate text-sm font-medium text-foreground">{session.user.name}</span>
						<span class="block text-xs text-muted-foreground capitalize">{session.user.role}</span>
					</DropdownMenu.Label>
					<DropdownMenu.Separator />
					<DropdownMenu.Item onSelect={() => lib.openSettings("account")}><UserCog />Account</DropdownMenu.Item>
					{#if platform.caps.signIn}
						<DropdownMenu.Item onSelect={() => platform.logout?.()}><LogOut />Sign out</DropdownMenu.Item>
					{/if}
				</DropdownMenu.Content>
			</DropdownMenu.Root>
		{:else if platform.caps.signIn}
			<IconButton label="Sign out" icon={LogOut} onclick={() => platform.logout?.()} />
		{/if}
	</div>
</header>

