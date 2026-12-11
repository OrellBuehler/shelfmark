<script lang="ts">
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import LogOut from "@lucide/svelte/icons/log-out";
	import { toast } from "svelte-sonner";
	import { MIN_PASSWORD, accounts, tooShort, type AccountSession } from "#lib/accounts";
	import { Badge } from "#lib/components/ui/badge";
	import { Button } from "#lib/components/ui/button";
	import * as Dialog from "#lib/components/ui/dialog";
	import { Input } from "#lib/components/ui/input";
	import { Label } from "#lib/components/ui/label";
	import { errorMessage, formatDateTime } from "#lib/format";
	import { platform } from "#lib/platform";
	import { session } from "#lib/platform/session.svelte";

	let { open = $bindable(false) }: { open: boolean } = $props();

	let current = $state("");
	let next = $state("");
	let confirm = $state("");
	let passwordError = $state("");
	let saving = $state(false);
	let list = $state.raw<AccountSession[] | null>(null);
	let listError = $state("");
	let revoking = $state<string | null>(null);

	const sorted = $derived(list ? [...list].sort((a, b) => Number(b.current) - Number(a.current) || b.lastSeen - a.lastSeen) : null);
	const ready = $derived(!!current && !!next && !!confirm);

	$effect(() => {
		if (open && !session.proxy) void load();
		else {
			current = next = confirm = passwordError = listError = "";
			list = null;
		}
	});

	async function load() {
		listError = "";
		try {
			list = await accounts.sessions();
		} catch (e) {
			listError = errorMessage(e);
		}
	}

	async function changePassword(e: SubmitEvent) {
		e.preventDefault();
		if (saving || !ready) return;
		if (tooShort(next)) return void (passwordError = `The new password needs at least ${MIN_PASSWORD} characters`);
		if (next !== confirm) return void (passwordError = "The new passwords do not match");
		saving = true;
		passwordError = "";
		try {
			await accounts.changePassword(current, next);
			current = next = confirm = "";
			toast.success("Password changed", { description: "Your other sessions were signed out." });
			await load();
		} catch (err) {
			passwordError = errorMessage(err);
		} finally {
			saving = false;
		}
	}

	async function revoke(s: AccountSession) {
		revoking = s.id;
		listError = "";
		try {
			await accounts.revokeSession(s.id);
			list = list?.filter((x) => x.id !== s.id) ?? null;
		} catch (e) {
			listError = errorMessage(e);
		} finally {
			revoking = null;
		}
	}

	function when(ms: number) {
		return formatDateTime(new Date(ms).toISOString());
	}

	function device(agent: string) {
		if (!/^Mozilla\//.test(agent)) return agent || "Unknown device";
		const browser = /Edg\//.test(agent) ? "Edge" : /Firefox\//.test(agent) ? "Firefox" : /Chrome\//.test(agent) ? "Chrome" : /Safari\//.test(agent) ? "Safari" : "Browser";
		const system = /Android/.test(agent)
			? "Android"
			: /iPhone|iPad/.test(agent)
				? "iOS"
				: /Windows/.test(agent)
					? "Windows"
					: /Mac OS X/.test(agent)
						? "macOS"
						: /Linux/.test(agent)
							? "Linux"
							: "";
		return system ? `${browser} on ${system}` : browser;
	}
</script>

<Dialog.Root bind:open>
	<Dialog.Content class="flex max-h-[min(90vh,720px)] flex-col gap-0 overflow-hidden p-0 sm:max-w-lg">
		<header class="border-b py-3.5 pr-14 pl-6">
			<Dialog.Title class="text-base font-semibold">Account</Dialog.Title>
			<Dialog.Description class="mt-0.5 text-xs text-muted-foreground">Your sign-in and the devices that use it.</Dialog.Description>
		</header>

		<div class="thin-scroll min-h-0 flex-1 space-y-6 overflow-y-auto p-6">
			{#if session.user}
				<div class="flex items-center gap-3">
					<span class="min-w-0 truncate text-base font-semibold">{session.user.name}</span>
					<Badge variant="secondary" class="capitalize">{session.user.role}</Badge>
				</div>
			{/if}

			{#if !session.proxy}
				<section class="space-y-3" aria-labelledby="account-password">
					<h3 id="account-password" class="text-sm font-semibold">Change password</h3>
					<form class="grid gap-3" onsubmit={changePassword}>
						<div class="grid gap-2">
							<Label for="account-current">Current password</Label>
							<Input id="account-current" type="password" autocomplete="current-password" bind:value={current} />
						</div>
						<div class="grid gap-2">
							<Label for="account-new">New password</Label>
							<Input id="account-new" type="password" autocomplete="new-password" bind:value={next} aria-describedby="account-new-hint" />
							<p id="account-new-hint" class="text-xs text-muted-foreground">At least {MIN_PASSWORD} characters.</p>
						</div>
						<div class="grid gap-2">
							<Label for="account-confirm">Repeat new password</Label>
							<Input id="account-confirm" type="password" autocomplete="new-password" bind:value={confirm} />
						</div>
						{#if passwordError}
							<p class="text-[13px] text-destructive" role="alert">{passwordError}</p>
						{/if}
						<div>
							<Button type="submit" size="sm" disabled={saving || !ready}>
								{#if saving}<LoaderCircle class="animate-spin" />{/if}
								Change password
							</Button>
						</div>
					</form>
				</section>
			{/if}

			{#if !session.proxy}
				<section class="space-y-3" aria-labelledby="account-sessions">
					<h3 id="account-sessions" class="text-sm font-semibold">Sessions</h3>
					{#if listError}
						<p class="text-[13px] text-destructive" role="alert">{listError}</p>
					{/if}
					{#if sorted}
						<ul class="space-y-2">
							{#each sorted as s (s.id)}
								<li class="flex items-center gap-3 rounded-lg border bg-card p-3">
									<div class="min-w-0 flex-1">
										<div class="flex flex-wrap items-center gap-x-2 gap-y-1">
											<span class="truncate text-sm font-medium" title={s.agent}>{device(s.agent)}</span>
											{#if s.current}<Badge variant="secondary">This device</Badge>{/if}
										</div>
										<p class="mt-0.5 text-xs text-muted-foreground">
											Signed in {when(s.created)}{#if !s.current}{" · "}Last active {when(s.lastSeen)}{/if}
										</p>
									</div>
									{#if !s.current}
										<Button size="xs" variant="outline" disabled={revoking === s.id} onclick={() => revoke(s)}>
											{#if revoking === s.id}<LoaderCircle class="animate-spin" />{/if}
											Sign out
										</Button>
									{/if}
								</li>
							{/each}
						</ul>
					{:else if !listError}
						<div class="h-14 animate-pulse rounded-lg bg-muted"></div>
					{/if}
				</section>
			{/if}
		</div>

		{#if platform.caps.signIn}
			<footer class="flex justify-end border-t px-6 py-3">
				<Button variant="outline" size="sm" onclick={() => platform.logout?.()}><LogOut />Sign out</Button>
			</footer>
		{/if}
	</Dialog.Content>
</Dialog.Root>
