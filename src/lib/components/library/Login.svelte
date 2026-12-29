<script lang="ts">
	import KeyRound from "@lucide/svelte/icons/key-round";
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import { Button } from "#lib/components/ui/button";
	import * as Dialog from "#lib/components/ui/dialog";
	import { Input } from "#lib/components/ui/input";
	import { Label } from "#lib/components/ui/label";
	import { errorMessage } from "#lib/format";
	import { passkeysWork } from "#lib/passkeys";
	import { platform } from "#lib/platform";
	import { CodeNeeded, session } from "#lib/platform/session.svelte";
	import AppIcon from "./AppIcon.svelte";

	let name = $state(session.user?.name ?? "");
	let password = $state("");
	let code = $state("");
	let asking = $state(false);
	let recovery = $state(false);
	let error = $state("");
	let busy = $state(false);
	let nameInput = $state<HTMLInputElement | null>(null);
	let passwordInput = $state<HTMLInputElement | null>(null);
	let codeInput = $state<HTMLInputElement | null>(null);

	const message = $derived(error || session.error);

	$effect(() => {
		if (!session.started) nameInput?.focus();
	});

	$effect(() => {
		if (asking) codeInput?.focus();
	});

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (busy || !name.trim() || !password || (asking && !code.trim())) return;
		busy = true;
		error = "";
		try {
			await platform.login?.(name.trim(), password, asking ? code.trim() : undefined);
			back();
			password = "";
		} catch (err) {
			if (asking || !(err instanceof CodeNeeded)) error = errorMessage(err);
			else asking = true;
			(asking ? codeInput : passwordInput)?.select();
		} finally {
			busy = false;
		}
	}

	async function withPasskey() {
		busy = true;
		error = "";
		try {
			await platform.passkeyLogin?.();
		} catch (err) {
			error = errorMessage(err);
		} finally {
			busy = false;
		}
	}

	function back() {
		asking = recovery = false;
		code = error = "";
	}

	function switchCode() {
		recovery = !recovery;
		code = error = "";
		codeInput?.focus();
	}
</script>

{#snippet form()}
	{#if session.proxy}
		<div class="grid w-full gap-3">
			{#if session.error}
				<p class="text-[13px] text-destructive" role="alert">{session.error}</p>
			{/if}
			<Button onclick={() => location.reload()}>Reload</Button>
		</div>
	{:else if asking}
		<form class="grid w-full gap-3" onsubmit={submit}>
			<div class="grid gap-2">
				<Label for="login-code">{recovery ? "Recovery code" : "Code from your authenticator app"}</Label>
				<Input
					id="login-code"
					autocomplete={recovery ? "off" : "one-time-code"}
					inputmode={recovery ? "text" : "numeric"}
					placeholder={recovery ? "XXXX-XXXX-XXXX" : "000000"}
					spellcheck={false}
					bind:ref={codeInput}
					bind:value={code}
					aria-invalid={!!error}
					aria-describedby={error ? "login-error" : undefined}
				/>
			</div>
			{#if error}
				<p id="login-error" class="text-[13px] text-destructive" role="alert">{error}</p>
			{/if}
			<Button type="submit" disabled={busy || !code.trim()}>
				{#if busy}<LoaderCircle class="animate-spin" />{/if}
				Sign in
			</Button>
			<Button type="button" variant="outline" disabled={busy} onclick={switchCode}>
				{recovery ? "Use the authenticator app" : "Use a recovery code"}
			</Button>
			<Button type="button" variant="ghost" disabled={busy} onclick={back}>Back</Button>
		</form>
	{:else}
		<form class="grid w-full gap-3" onsubmit={submit}>
			<div class="grid gap-2">
				<Label for="login-name">Name</Label>
				<Input id="login-name" autocomplete="username" bind:ref={nameInput} bind:value={name} aria-invalid={!!error} />
			</div>
			<div class="grid gap-2">
				<Label for="login-password">Password</Label>
				<Input
					id="login-password"
					type="password"
					autocomplete="current-password"
					bind:ref={passwordInput}
					bind:value={password}
					aria-invalid={!!error}
					aria-describedby={message ? "login-error" : undefined}
				/>
			</div>
			{#if message}
				<p id="login-error" class="text-[13px] text-destructive" role="alert">{message}</p>
			{/if}
			<Button type="submit" disabled={busy || !name.trim() || !password}>
				{#if busy}<LoaderCircle class="animate-spin" />{/if}
				Sign in
			</Button>
			{#if passkeysWork}
				<Button type="button" variant="outline" disabled={busy} onclick={withPasskey}><KeyRound />Sign in with a passkey</Button>
			{/if}
		</form>
	{/if}
{/snippet}

{#if session.started}
	<Dialog.Root open>
		<Dialog.Content
			class="sm:max-w-sm"
			showCloseButton={false}
			escapeKeydownBehavior="ignore"
			interactOutsideBehavior="ignore"
			onOpenAutoFocus={(e) => {
				if (!name) return;
				e.preventDefault();
				passwordInput?.focus();
			}}
		>
			<Dialog.Header>
				<Dialog.Title>Sign in again</Dialog.Title>
				<Dialog.Description>
					{session.proxy ? "Your session has ended." : "Your session has ended. Sign in to carry on where you left off."}
				</Dialog.Description>
			</Dialog.Header>
			{@render form()}
		</Dialog.Content>
	</Dialog.Root>
{:else}
	<div class="flex size-full items-center justify-center overflow-auto bg-background p-6">
		<div class="flex w-full max-w-xs flex-col items-center gap-8 py-8">
			<div class="flex flex-col items-center gap-4 text-center">
				<AppIcon class="size-20 drop-shadow-md" />
				<div>
					<h1 class="text-2xl font-semibold tracking-tight">Shelfmark</h1>
					<p class="mt-1 text-sm text-muted-foreground">Sign in to your library.</p>
				</div>
			</div>
			{@render form()}
			{#if session.version}
				<p class="text-xs text-muted-foreground tabular-nums">v{session.version}</p>
			{/if}
		</div>
	</div>
{/if}
