<script lang="ts">
	import Cloud from "@lucide/svelte/icons/cloud";
	import Headphones from "@lucide/svelte/icons/headphones";
	import KeyRound from "@lucide/svelte/icons/key-round";
	import Mail from "@lucide/svelte/icons/mail";
	import Palette from "@lucide/svelte/icons/palette";
	import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
	import UserCog from "@lucide/svelte/icons/user-cog";
	import Users from "@lucide/svelte/icons/users";
	import { Badge } from "#lib/components/ui/badge";
	import { platform } from "#lib/platform";
	import { session } from "#lib/platform/session.svelte";
	import { audio } from "#lib/stores/audio.svelte";
	import { lib } from "#lib/stores/library.svelte";
	import { updater } from "#lib/updater.svelte";
	import { cn } from "#lib/utils";
	import AccessTokens from "./AccessTokens.svelte";
	import AccountSettings from "./AccountSettings.svelte";
	import AppearanceSettings from "./AppearanceSettings.svelte";
	import AudibleSettings from "./AudibleSettings.svelte";
	import AudiobookSettings from "./AudiobookSettings.svelte";
	import IssuesPanel from "./IssuesPanel.svelte";
	import KindleEmail from "./KindleEmail.svelte";
	import UsersSettings from "./UsersSettings.svelte";

	const issueCount = $derived(new Set(audio.status.issues.map((i) => i.set ?? `${i.rootId}|${i.path}`)).size);
	const groups = $derived(
		[
			{
				label: "You",
				items: [
					...(platform.caps.accounts && session.user ? [{ id: "account", label: "Account", icon: UserCog, count: 0 }] : []),
					{ id: "appearance", label: "Appearance", icon: Palette, count: 0 },
					{ id: "audible", label: "Audible", icon: Cloud, count: 0 },
					...(platform.caps.kindle
						? [
								{ id: "kindle", label: "Send to Kindle email", icon: Mail, count: 0 },
								{ id: "tokens", label: "Access tokens", icon: KeyRound, count: 0 }
							]
						: [])
				]
			},
			{
				label: "Library",
				items: session.isAdmin
					? [
							{ id: "audiobooks", label: "Audiobooks", icon: Headphones, count: 0 },
							{ id: "issues", label: "Issues", icon: TriangleAlert, count: issueCount }
						]
					: []
			},
			{
				label: "Server",
				items: session.isAdmin && platform.caps.accounts ? [{ id: "users", label: "Users", icon: Users, count: 0 }] : []
			}
		].filter((g) => g.items.length)
	);
	const all = $derived(groups.flatMap((g) => g.items));
	const shown = $derived(all.some((s) => s.id === lib.settingsSection) ? lib.settingsSection : all[0].id);

	let nav = $state<HTMLElement>();

	$effect(() => {
		void shown;
		nav?.querySelector("[aria-current]")?.scrollIntoView({ block: "nearest", inline: "center" });
	});
</script>

<div class="flex h-full min-h-0 flex-col bg-background sm:flex-row">
	<nav bind:this={nav} class="thin-scroll flex shrink-0 gap-1 overflow-x-auto border-b p-2 sm:w-60 sm:flex-col sm:gap-4 sm:overflow-x-visible sm:overflow-y-auto sm:border-r sm:border-b-0 sm:p-4" aria-label="Settings sections">
		<h1 class="hidden px-2.5 text-lg font-semibold sm:block">Settings</h1>
		{#each groups as group (group.label)}
			<div class="flex shrink-0 gap-1 sm:flex-col">
				<p class="hidden px-2.5 pb-1 text-[11px] font-semibold tracking-wide text-muted-foreground uppercase sm:block">{group.label}</p>
				{#each group.items as item (item.id)}
					<button
						type="button"
						class={cn(
							"flex shrink-0 items-center gap-2 rounded-md px-2.5 py-1.5 phone:py-2 text-left text-[13px] font-medium whitespace-nowrap text-muted-foreground outline-none hover:bg-accent/60 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring",
							shown === item.id && "bg-accent text-foreground"
						)}
						aria-current={shown === item.id ? "page" : undefined}
						onclick={() => (lib.settingsSection = item.id)}
					>
						<item.icon class="size-4 shrink-0" />
						<span class="flex-1">{item.label}</span>
						{#if item.count}<Badge variant="secondary" class="tabular-nums">{item.count}</Badge>{/if}
					</button>
				{/each}
			</div>
		{/each}
		{#if updater.current && !platform.caps.updater}
			<p class="mt-auto hidden px-2.5 text-xs text-muted-foreground tabular-nums sm:block">Shelfmark {updater.current}</p>
		{:else if updater.current}
			<button
				type="button"
				class="mt-auto hidden rounded-md px-2.5 py-1.5 text-left text-xs text-muted-foreground tabular-nums outline-none hover:bg-accent/60 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring sm:block"
				title={updater.available ? `Update to ${updater.available.version}` : "Check for updates"}
				disabled={updater.checking}
				onclick={() => updater.check(true)}
			>
				<span class="block">Shelfmark {updater.current}</span>
				<span class="block text-foreground">{updater.available ? "Update available" : updater.checking ? "Checking" : "Check for updates"}</span>
			</button>
		{/if}
	</nav>

	{#if shown === "issues"}
		<div class="min-h-0 min-w-0 flex-1"><IssuesPanel /></div>
	{:else}
		<div class="thin-scroll min-h-0 min-w-0 flex-1 overflow-y-auto">
			<div class="mx-auto w-full max-w-3xl p-4 sm:p-8">
				{#if shown === "account"}
					<AccountSettings />
				{:else if shown === "appearance"}
					<AppearanceSettings />
				{:else if shown === "audible"}
					<AudibleSettings onaudiobooks={() => (lib.settingsSection = "audiobooks")} />
				{:else if shown === "kindle"}
					<KindleEmail />
				{:else if shown === "tokens"}
					<AccessTokens />
				{:else if shown === "users"}
					<UsersSettings />
				{:else}
					<AudiobookSettings onissues={() => (lib.settingsSection = "issues")} />
				{/if}
			</div>
		</div>
	{/if}
</div>
