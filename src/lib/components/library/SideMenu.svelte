<script lang="ts">
	import LogOut from "@lucide/svelte/icons/log-out";
	import Palette from "@lucide/svelte/icons/palette";
	import PanelLeft from "@lucide/svelte/icons/panel-left";
	import Settings from "@lucide/svelte/icons/settings";
	import Tablet from "@lucide/svelte/icons/tablet-smartphone";
	import UserCog from "@lucide/svelte/icons/user-cog";
	import * as DropdownMenu from "#lib/components/ui/dropdown-menu";
	import * as Popover from "#lib/components/ui/popover";
	import { platform } from "#lib/platform";
	import { session } from "#lib/platform/session.svelte";
	import { lib } from "#lib/stores/library.svelte";
	import { cn } from "#lib/utils";
	import Activity from "./Activity.svelte";
	import Browse from "./Browse.svelte";
	import IconButton from "./IconButton.svelte";
	import LibrarySwitcher from "./LibrarySwitcher.svelte";
	import { pages } from "./pages";
	import ThemePicker from "./ThemePicker.svelte";

	const wide = $derived(lib.sidebarOpen);
	const user = $derived(platform.caps.accounts ? session.user : null);
</script>

{#snippet entry(label: string, Icon: typeof Settings, on: boolean, onclick: () => void)}
	{#if wide}
		<button
			type="button"
			aria-current={on ? "page" : undefined}
			class={cn(
				"flex h-9 w-full items-center gap-2.5 rounded-lg px-2.5 text-left text-sm font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring",
				on ? "bg-soft text-soft-foreground" : "hover:bg-accent"
			)}
			{onclick}
		>
			<Icon class="size-4.5 shrink-0" />
			<span class="truncate">{label}</span>
		</button>
	{:else}
		<IconButton
			{label}
			icon={Icon}
			side="right"
			size="icon-lg"
			aria-current={on ? "page" : undefined}
			class={cn("[&_svg]:size-4.5!", on && "bg-soft text-soft-foreground hover:bg-soft hover:text-soft-foreground dark:hover:bg-soft")}
			{onclick}
		/>
	{/if}
{/snippet}

<nav class="flex h-full min-h-0 flex-col gap-3 text-sidebar-foreground" aria-label="Main">
	<div class={cn("flex items-center gap-1", !wide && "flex-col")}>
		<LibrarySwitcher />
		<IconButton
			label={wide ? "Collapse the menu" : "Expand the menu"}
			shortcut="Ctrl+B"
			side={wide ? "bottom" : "right"}
			icon={PanelLeft}
			aria-expanded={wide}
			class="aria-expanded:bg-transparent aria-expanded:hover:bg-muted"
			onclick={() => (lib.sidebarOpen = !lib.sidebarOpen)}
		/>
	</div>
	<div class="flex flex-col gap-0.5">
		{#each pages() as p (p.value)}
			{@render entry(p.label, p.icon, lib.page === p.value, () => (lib.page = p.value))}
		{/each}
		{#if platform.caps.devices}
			{@render entry("Devices", Tablet, false, () => (lib.devicesOpen = true))}
		{/if}
	</div>
	<div class="min-h-0 flex-1">
		{#if wide}<Browse />{/if}
	</div>
	<Activity />
	<div class={cn("flex items-center gap-0.5", !wide && "flex-col-reverse")}>
		{#if user}
			<DropdownMenu.Root>
				<DropdownMenu.Trigger>
					{#snippet child({ props })}
						<button
							{...props}
							type="button"
							aria-label="Account"
							class="flex h-10 min-w-0 flex-1 items-center gap-2.5 rounded-lg px-1.5 text-left text-sm font-medium outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring aria-expanded:bg-accent"
						>
							<span class="flex size-7 shrink-0 items-center justify-center rounded-full bg-primary text-xs font-semibold text-primary-foreground uppercase">
								{[...user.name][0]}
							</span>
							{#if wide}<span class="truncate">{user.name}</span>{/if}
						</button>
					{/snippet}
				</DropdownMenu.Trigger>
				<DropdownMenu.Content align="start" side={wide ? "top" : "right"} class="w-52">
					<DropdownMenu.Label class="px-2 py-1.5 font-normal">
						<span class="block truncate text-sm font-medium text-foreground">{user.name}</span>
						<span class="block text-xs text-muted-foreground capitalize">{user.role}</span>
					</DropdownMenu.Label>
					<DropdownMenu.Separator />
					<DropdownMenu.Item onSelect={() => lib.openSettings("account")}><UserCog />Account</DropdownMenu.Item>
					{#if platform.caps.signIn}
						<DropdownMenu.Item onSelect={() => platform.logout?.()}><LogOut />Sign out</DropdownMenu.Item>
					{/if}
				</DropdownMenu.Content>
			</DropdownMenu.Root>
		{:else if platform.caps.signIn}
			<IconButton label="Sign out" side={wide ? "top" : "right"} icon={LogOut} size="icon-lg" onclick={() => platform.logout?.()} />
		{/if}
		<Popover.Root>
			<Popover.Trigger>
				{#snippet child({ props })}
					<IconButton {...props} label="Theme" side={wide ? "top" : "right"} icon={Palette} size="icon-lg" class={cn("[&_svg]:size-4.5!", !user && wide && "order-last")} />
				{/snippet}
			</Popover.Trigger>
			<Popover.Content side={wide ? "top" : "right"} align="end" collisionPadding={10} class="w-72 p-3"><ThemePicker /></Popover.Content>
		</Popover.Root>
		{#if user || !wide}
			<IconButton
				label="Settings"
				side={wide ? "top" : "right"}
				icon={Settings}
				size="icon-lg"
				aria-current={lib.page === "settings" ? "page" : undefined}
				class={cn("[&_svg]:size-4.5!", lib.page === "settings" && "bg-soft text-soft-foreground hover:bg-soft hover:text-soft-foreground dark:hover:bg-soft")}
				onclick={() => (lib.page = "settings")}
			/>
		{:else}
			{@render entry("Settings", Settings, lib.page === "settings", () => (lib.page = "settings"))}
		{/if}
	</div>
</nav>
