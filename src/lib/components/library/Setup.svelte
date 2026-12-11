<script lang="ts">
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import { Button } from "#lib/components/ui/button";
	import { Input } from "#lib/components/ui/input";
	import { Label } from "#lib/components/ui/label";
	import { MIN_PASSWORD } from "#lib/accounts";
	import { errorMessage } from "#lib/format";
	import { platform } from "#lib/platform";
	import { session } from "#lib/platform/session.svelte";
	import AppIcon from "./AppIcon.svelte";

	let code = $state("");
	let name = $state("");
	let password = $state("");
	let confirm = $state("");
	let error = $state("");
	let busy = $state(false);
	let codeInput = $state<HTMLInputElement | null>(null);

	const message = $derived(error || session.error);
	const ready = $derived(!!code.trim() && !!name.trim() && !!password && !!confirm);

	$effect(() => {
		codeInput?.focus();
	});

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (busy || !ready) return;
		if (password.length < MIN_PASSWORD) return void (error = `The password needs at least ${MIN_PASSWORD} characters`);
		if (password !== confirm) return void (error = "The passwords do not match");
		busy = true;
		error = "";
		try {
			await platform.setup?.(code.trim(), name.trim(), password);
			password = confirm = "";
		} catch (err) {
			error = errorMessage(err);
		} finally {
			busy = false;
		}
	}
</script>

<div class="flex size-full items-center justify-center overflow-auto bg-background p-6">
	<div class="flex w-full max-w-xs flex-col items-center gap-8 py-8">
		<div class="flex flex-col items-center gap-4 text-center">
			<AppIcon class="size-20 drop-shadow-md" />
			<div>
				<h1 class="text-2xl font-semibold tracking-tight">Set up Shelfmark</h1>
				<p class="mt-1 text-sm text-muted-foreground">Create the first admin account.</p>
			</div>
		</div>
		<form class="grid w-full gap-3" onsubmit={submit}>
			<div class="grid gap-2">
				<Label for="setup-code">Setup code</Label>
				<Input id="setup-code" autocomplete="off" spellcheck="false" bind:ref={codeInput} bind:value={code} aria-describedby="setup-code-hint" />
				<p id="setup-code-hint" class="text-xs text-muted-foreground">The code is printed in the server log.</p>
			</div>
			<div class="grid gap-2">
				<Label for="setup-name">Name</Label>
				<Input id="setup-name" autocomplete="username" bind:value={name} />
			</div>
			<div class="grid gap-2">
				<Label for="setup-password">Password</Label>
				<Input
					id="setup-password"
					type="password"
					autocomplete="new-password"
					bind:value={password}
					aria-describedby="setup-password-hint"
				/>
				<p id="setup-password-hint" class="text-xs text-muted-foreground">At least {MIN_PASSWORD} characters.</p>
			</div>
			<div class="grid gap-2">
				<Label for="setup-confirm">Repeat password</Label>
				<Input id="setup-confirm" type="password" autocomplete="new-password" bind:value={confirm} />
			</div>
			{#if message}
				<p class="text-[13px] text-destructive" role="alert">{message}</p>
			{/if}
			<Button type="submit" disabled={busy || !ready}>
				{#if busy}<LoaderCircle class="animate-spin" />{/if}
				Create account
			</Button>
		</form>
		{#if session.version}
			<p class="text-xs text-muted-foreground tabular-nums">v{session.version}</p>
		{/if}
	</div>
</div>
