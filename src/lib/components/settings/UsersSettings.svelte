<script lang="ts">
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import Trash from "@lucide/svelte/icons/trash";
	import { onMount } from "svelte";
	import { toast } from "svelte-sonner";
	import { MIN_PASSWORD, accounts, tooShort, type AccountUser, type UserPatch } from "#lib/accounts";
	import { Badge } from "#lib/components/ui/badge";
	import { Button } from "#lib/components/ui/button";
	import { Input } from "#lib/components/ui/input";
	import { Label } from "#lib/components/ui/label";
	import * as Select from "#lib/components/ui/select";
	import { errorMessage, formatDate, plural } from "#lib/format";
	import { session, type Role } from "#lib/platform/session.svelte";
	import { cn } from "#lib/utils";

	const ROLES: { value: Role; label: string }[] = [
		{ value: "admin", label: "Admin" },
		{ value: "member", label: "Member" }
	];

	let users = $state.raw<AccountUser[] | null>(null);
	let loadError = $state("");
	let error = $state("");
	let busy = $state<number | null>(null);

	let name = $state("");
	let password = $state("");
	let role = $state<Role>("member");
	let addError = $state("");
	let adding = $state(false);

	let resetting = $state<number | null>(null);
	let resetPassword = $state("");
	let resetError = $state("");
	let deleting = $state<number | null>(null);
	let unlocking = $state<number | null>(null);

	const proxy = $derived(session.proxy);
	const canAdd = $derived(!!name.trim() && (proxy || !!password));

	onMount(() => void load());

	async function load() {
		loadError = "";
		try {
			users = await accounts.users();
		} catch (e) {
			loadError = errorMessage(e);
		}
	}

	function replace(updated: AccountUser) {
		users = users?.map((u) => (u.id === updated.id ? updated : u)) ?? null;
		if (updated.id === session.user?.id) session.user = { id: updated.id, name: updated.name, role: updated.role };
	}

	async function add(e: SubmitEvent) {
		e.preventDefault();
		if (adding || !canAdd) return;
		if (!proxy && tooShort(password)) return void (addError = `The password needs at least ${MIN_PASSWORD} characters`);
		adding = true;
		addError = "";
		try {
			const created = await accounts.createUser(name.trim(), role, proxy ? undefined : password);
			users = [...(users ?? []), created];
			name = password = "";
			role = "member";
		} catch (err) {
			addError = errorMessage(err);
		} finally {
			adding = false;
		}
	}

	async function update(u: AccountUser, patch: UserPatch) {
		busy = u.id;
		error = "";
		try {
			replace(await accounts.updateUser(u.id, patch));
			return true;
		} catch (e) {
			error = errorMessage(e);
			await load();
			return false;
		} finally {
			busy = null;
		}
	}

	async function setPassword(e: SubmitEvent, u: AccountUser) {
		e.preventDefault();
		if (!resetPassword) return;
		if (tooShort(resetPassword)) return void (resetError = `The password needs at least ${MIN_PASSWORD} characters`);
		resetError = "";
		if (await update(u, { password: resetPassword })) {
			resetting = null;
			toast.success(`Password changed for ${u.name}`);
		}
	}

	async function remove(u: AccountUser) {
		busy = u.id;
		error = "";
		deleting = null;
		try {
			await accounts.deleteUser(u.id);
			users = users?.filter((x) => x.id !== u.id) ?? null;
		} catch (e) {
			error = errorMessage(e);
		} finally {
			busy = null;
		}
	}

	async function unlock(u: AccountUser) {
		busy = u.id;
		error = "";
		unlocking = null;
		try {
			await accounts.resetSignInMethods(u.id);
			replace({ ...u, twoFactor: false, passkeys: 0 });
			toast.success(`${u.name} signs in with the password alone again`);
		} catch (e) {
			error = errorMessage(e);
		} finally {
			busy = null;
		}
	}

	function toggleReset(u: AccountUser) {
		resetting = resetting === u.id ? null : u.id;
		resetPassword = resetError = "";
		deleting = unlocking = null;
	}

	function toggleDelete(u: AccountUser) {
		deleting = deleting === u.id ? null : u.id;
		resetting = unlocking = null;
	}

	function toggleUnlock(u: AccountUser) {
		unlocking = unlocking === u.id ? null : u.id;
		resetting = deleting = null;
	}

	function extras(u: AccountUser) {
		return [u.twoFactor && "two-factor", u.passkeys && plural(u.passkeys, "passkey")].filter(Boolean).join(" and ");
	}

	function roleLabel(value: string) {
		return ROLES.find((r) => r.value === value)?.label ?? value;
	}
</script>

{#snippet roleSelect(value: Role, onchange: (role: Role) => void, label: string, disabled = false)}
	<Select.Root type="single" {value} onValueChange={(v) => onchange(v as Role)} {disabled}>
		<Select.Trigger class="w-28" size="sm" aria-label={label}>
			<span class="truncate">{roleLabel(value)}</span>
		</Select.Trigger>
		<Select.Content>
			{#each ROLES as r (r.value)}
				<Select.Item value={r.value} label={r.label}>{r.label}</Select.Item>
			{/each}
		</Select.Content>
	</Select.Root>
{/snippet}

<div class="space-y-4">
	<div class="flex items-baseline gap-3">
		<h2 class="text-xl font-bold tracking-tight">Users</h2>
		{#if users}<span class="ml-auto text-xs text-muted-foreground tabular-nums">{plural(users.length, "user")}</span>{/if}
	</div>
	<p class="text-[13px] text-muted-foreground">
		Admins manage the library and its users. Members can browse, read, download and keep their own shelf.
		{#if proxy}People are added automatically when they first sign in through your proxy.{/if}
	</p>

	<form class="space-y-3 rounded-2xl bg-card p-4" onsubmit={add} aria-label="Add a user">
		<h3 class="text-base font-semibold">Add a user</h3>
		<div class={cn("grid gap-3", proxy ? "sm:grid-cols-[1fr_auto]" : "sm:grid-cols-[1fr_1fr_auto]")}>
			<div class="grid gap-2">
				<Label for="user-name">Name</Label>
				<Input id="user-name" autocomplete="off" bind:value={name} oninput={() => (addError = "")} />
			</div>
			{#if !proxy}
				<div class="grid gap-2">
					<Label for="user-password">Password</Label>
					<Input id="user-password" type="password" autocomplete="new-password" bind:value={password} oninput={() => (addError = "")} aria-describedby="user-password-hint" />
				</div>
			{/if}
			<div class="grid content-start gap-2">
				<Label>Role</Label>
				{@render roleSelect(role, (r) => ((role = r), (addError = "")), "Role for the new user")}
			</div>
		</div>
		{#if !proxy}
			<p id="user-password-hint" class="text-xs text-muted-foreground">Passwords need at least {MIN_PASSWORD} characters.</p>
		{/if}
		{#if addError}
			<p class="text-[13px] text-destructive" role="alert">{addError}</p>
		{/if}
		<Button type="submit" size="sm" disabled={adding || !canAdd}>
			{#if adding}<LoaderCircle class="animate-spin" />{/if}
			Add user
		</Button>
	</form>

	{#if error}
		<p class="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-[13px] text-destructive" role="alert">{error}</p>
	{/if}

	{#if loadError}
		<p class="text-[13px] text-destructive" role="alert">{loadError}</p>
		<Button size="sm" variant="outline" onclick={load}>Try again</Button>
	{:else if !users}
		<div class="h-16 animate-pulse rounded-2xl bg-muted"></div>
	{:else}
		<ul class="space-y-2.5">
			{#each users as u (u.id)}
				{@const self = u.id === session.user?.id}
				<li class={cn("rounded-2xl bg-card p-4", u.disabled && "opacity-80")}>
					<div class="flex flex-wrap items-center gap-x-3 gap-y-2">
						<div class="min-w-0 flex-1 phone:basis-full">
							<div class="flex flex-wrap items-center gap-x-2 gap-y-1">
								<span class="truncate text-sm font-medium">{u.name}</span>
								{#if self}<Badge variant="secondary">You</Badge>{/if}
								{#if u.disabled}<Badge variant="outline">Disabled</Badge>{/if}
							</div>
							<p class="mt-0.5 text-xs text-muted-foreground">
								Added {formatDate(new Date(u.created).toISOString())}{#if !proxy && !u.hasPassword}{" · "}No password set{/if}{#if !proxy && extras(u)}{" · "}With {extras(u)}{/if}
							</p>
						</div>
						{@render roleSelect(u.role, (r) => r !== u.role && update(u, { role: r }), `Role for ${u.name}`, busy === u.id)}
						<div class="flex shrink-0 items-center gap-1 phone:shrink phone:flex-wrap">
							{#if !proxy}
								<Button size="xs" variant="outline" disabled={busy === u.id} onclick={() => toggleReset(u)}>Reset password</Button>
								{#if !self && extras(u)}
									<Button size="xs" variant="outline" disabled={busy === u.id} onclick={() => toggleUnlock(u)}>Remove {extras(u)}</Button>
								{/if}
							{/if}
							<Button size="xs" variant="outline" disabled={busy === u.id} onclick={() => update(u, { disabled: !u.disabled })}>
								{u.disabled ? "Enable" : "Disable"}
							</Button>
							<Button
								size="icon-xs"
								variant="ghost"
								aria-label="Delete {u.name}"
								title={self ? "You cannot delete your own account" : "Delete user"}
								disabled={busy === u.id || self}
								onclick={() => toggleDelete(u)}
							>
								<Trash />
							</Button>
						</div>
					</div>

					{#if resetting === u.id}
						<form class="mt-3 grid gap-2 rounded-md bg-muted p-2.5" onsubmit={(e) => setPassword(e, u)}>
							<Label for="reset-{u.id}">New password for {u.name}</Label>
							<div class="flex flex-wrap items-center gap-2">
								<Input id="reset-{u.id}" class="min-w-0 flex-1" type="password" autocomplete="new-password" bind:value={resetPassword} />
								<Button size="sm" variant="ghost" type="button" onclick={() => toggleReset(u)}>Cancel</Button>
								<Button size="sm" type="submit" disabled={busy === u.id || !resetPassword}>Set password</Button>
							</div>
							<p class="text-xs text-muted-foreground">At least {MIN_PASSWORD} characters. {u.name} is signed out everywhere.</p>
							{#if resetError}
								<p class="text-[13px] text-destructive" role="alert">{resetError}</p>
							{/if}
						</form>
					{/if}

					{#if unlocking === u.id}
						<div class="mt-3 flex flex-wrap items-center gap-2 rounded-md bg-destructive/10 p-2.5 text-[13px]">
							<span class="min-w-0 flex-1">
								Remove {extras(u)} from {u.name}? They are signed out everywhere and then need only their password. Use this when they have lost their phone.
							</span>
							<Button size="xs" variant="ghost" onclick={() => (unlocking = null)}>Cancel</Button>
							<Button size="xs" variant="destructive" onclick={() => unlock(u)}>Remove</Button>
						</div>
					{/if}

					{#if deleting === u.id}
						<div class="mt-3 flex flex-wrap items-center gap-2 rounded-md bg-destructive/10 p-2.5 text-[13px]">
							<span class="min-w-0 flex-1">
								Delete {u.name}? They can no longer sign in and their Audible sign-in is removed from the server. Their reading progress and notes are kept.
							</span>
							<Button size="xs" variant="ghost" onclick={() => (deleting = null)}>Cancel</Button>
							<Button size="xs" variant="destructive" onclick={() => remove(u)}>Delete</Button>
						</div>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
</div>
