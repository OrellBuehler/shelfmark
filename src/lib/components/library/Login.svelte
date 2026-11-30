<script lang="ts">
	import LoaderCircle from "@lucide/svelte/icons/loader-circle";
	import { Button } from "#lib/components/ui/button";
	import * as Dialog from "#lib/components/ui/dialog";
	import { Input } from "#lib/components/ui/input";
	import { Label } from "#lib/components/ui/label";
	import { errorMessage } from "#lib/format";
	import { platform } from "#lib/platform";
	import { session } from "#lib/platform/session.svelte";
	import AppIcon from "./AppIcon.svelte";

	let password = $state("");
	let error = $state("");
	let busy = $state(false);
	let input = $state<HTMLInputElement | null>(null);

	const message = $derived(error || session.error);

	$effect(() => {
		if (!session.started) input?.focus();
	});

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (busy || !password) return;
		busy = true;
		error = "";
		try {
			await platform.login?.(password);
			password = "";
		} catch (err) {
			error = errorMessage(err);
			input?.select();
		} finally {
			busy = false;
		}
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
	{:else}
		<form class="grid w-full gap-3" onsubmit={submit}>
			<div class="grid gap-2">
				<Label for="login-password">Password</Label>
				<Input
					id="login-password"
					type="password"
					autocomplete="current-password"
					bind:ref={input}
					bind:value={password}
					aria-invalid={!!error}
					aria-describedby={message ? "login-error" : undefined}
				/>
			</div>
			{#if message}
				<p id="login-error" class="text-[13px] text-destructive" role="alert">{message}</p>
			{/if}
			<Button type="submit" disabled={busy || !password}>
				{#if busy}<LoaderCircle class="animate-spin" />{/if}
				Sign in
			</Button>
		</form>
	{/if}
{/snippet}

{#if session.started}
	<Dialog.Root open>
		<Dialog.Content class="sm:max-w-sm" showCloseButton={false} escapeKeydownBehavior="ignore" interactOutsideBehavior="ignore">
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
